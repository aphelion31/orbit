use chrono::{DateTime, Utc};
use dashmap::DashMap;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use uuid::Uuid;

use crate::core::{TestVariant, UtmParams};

const CACHE_TTL: Duration = Duration::from_secs(60);

#[derive(Clone, Debug)]
pub struct CachedDomain {
    pub id: Uuid,
    pub slug: String,
    pub is_primary: bool,
    pub verified: bool,
    pub placeholder_url: Option<String>,
    pub expired_url: Option<String>,
    pub not_found_url: Option<String>,
    pub case_sensitive: bool,
}

#[derive(Clone, Debug)]
pub struct CachedLink {
    pub id: Uuid,
    pub domain: String,
    pub key: String,
    pub url: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub image: Option<String>,
    pub proxy: bool,
    pub do_index: bool,
    pub disabled_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub expired_url: Option<String>,
    pub password_hash: Option<String>,
    pub ios_url: Option<String>,
    pub android_url: Option<String>,
    pub geo_map: Option<HashMap<String, String>>,
    pub test_variants: Vec<TestVariant>,
    pub test_completed: bool,
    pub utm: UtmParams,
    pub public_stats: bool,
    pub clicks: i64,
}

#[derive(Clone)]
struct CacheEntry<T> {
    value: T,
    inserted_at: Instant,
}

#[derive(Default)]
pub struct KlyroCache {
    links: DashMap<(String, String), CacheEntry<CachedLink>>,
    domains: DashMap<String, CachedDomain>,
    configured_short_domains: Vec<String>,
}

impl KlyroCache {
    pub fn with_configured_domains(configured_short_domains: Vec<String>) -> Self {
        Self {
            links: DashMap::new(),
            domains: DashMap::new(),
            configured_short_domains,
        }
    }

    pub fn get_link(&self, domain: &str, key: &str) -> Option<CachedLink> {
        let lookup_key = (domain.to_ascii_lowercase(), key.to_string());
        if let Some(entry) = self.links.get(&lookup_key) {
            if entry.inserted_at.elapsed() < CACHE_TTL {
                return Some(entry.value.clone());
            }
            drop(entry);
            self.links.remove(&lookup_key);
        }
        None
    }

    pub fn put_link(&self, link: CachedLink) {
        let lookup_key = (link.domain.to_ascii_lowercase(), link.key.clone());
        self.links.insert(
            lookup_key,
            CacheEntry {
                value: link,
                inserted_at: Instant::now(),
            },
        );
    }

    pub fn invalidate_link(&self, domain: &str, key: &str) {
        self.links
            .remove(&(domain.to_ascii_lowercase(), key.to_string()));
    }

    pub fn invalidate_domain_links(&self, domain: &str) {
        let dom = domain.to_ascii_lowercase();
        self.links.retain(|(d, _), _| d != &dom);
    }

    pub fn replace_domains(&self, list: Vec<CachedDomain>) {
        self.domains.clear();
        for d in list {
            self.domains.insert(d.slug.to_ascii_lowercase(), d);
        }
    }

    pub fn upsert_domain(&self, dom: CachedDomain) {
        self.domains.insert(dom.slug.to_ascii_lowercase(), dom);
    }

    pub fn remove_domain(&self, slug: &str) {
        let s = slug.to_ascii_lowercase();
        self.domains.remove(&s);
        self.invalidate_domain_links(&s);
    }

    pub fn get_domain(&self, host: &str) -> Option<CachedDomain> {
        self.domains
            .get(&host.to_ascii_lowercase())
            .map(|r| r.value().clone())
    }

    pub fn is_short_domain(&self, host: &str) -> bool {
        let norm = host
            .trim()
            .split(':')
            .next()
            .unwrap_or("")
            .trim_start_matches("www.")
            .to_ascii_lowercase();
        if norm.is_empty() {
            return false;
        }
        self.configured_short_domains.iter().any(|d| d == &norm)
            || self.domains.contains_key(&norm)
    }
}
