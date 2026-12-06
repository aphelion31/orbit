use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct KlyroConfig {
    pub web_dir: PathBuf,
    pub default_domain: String,
    pub short_domains: Vec<String>,
    pub public_base_url: Option<String>,
    pub secret_key: String,
    pub trust_proxy: bool,
}

impl KlyroConfig {
    pub fn from_env() -> Self {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    pub fn from_lookup<F: Fn(&str) -> Option<String>>(lookup: F) -> Self {
        let opt = |k: &str| {
            lookup(k)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };

        let web_dir = PathBuf::from(
            opt("KLYRO_WEB_DIR").unwrap_or_else(|| "web/tools/klyro/build/client".to_string()),
        );
        let default_domain = normalize_domain_host(
            &opt("KLYRO_DEFAULT_DOMAIN").unwrap_or_else(|| "go.circleit.dev".to_string()),
        );

        let mut short_domains: Vec<String> = opt("KLYRO_SHORT_DOMAINS")
            .map(|raw| {
                raw.split(',')
                    .map(normalize_domain_host)
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        if !default_domain.is_empty() && !short_domains.contains(&default_domain) {
            short_domains.insert(0, default_domain.clone());
        }

        let public_base_url = opt("KLYRO_PUBLIC_BASE_URL").map(|s| s.trim_end_matches('/').to_string());
        let secret_key = opt("SECRET_KEY")
            .or_else(|| opt("SECRET_KEY_BASE"))
            .unwrap_or_else(|| "orbit-klyro-dev-secret".to_string());
        let trust_proxy = opt("TRUST_PROXY")
            .map(|v| !matches!(v.to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off"))
            .unwrap_or(true);

        Self {
            web_dir,
            default_domain,
            short_domains,
            public_base_url,
            secret_key,
            trust_proxy,
        }
    }
}

pub fn normalize_domain_host(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .trim()
        .trim_start_matches("www.")
        .to_ascii_lowercase();
    idna::domain_to_ascii(&trimmed).unwrap_or(trimmed)
}
