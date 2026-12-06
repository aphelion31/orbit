-- Klyro PostgreSQL schema (`db_orbit_klyro`)

CREATE TABLE IF NOT EXISTS klyro_domains (
    id UUID PRIMARY KEY,
    slug TEXT NOT NULL UNIQUE,
    is_primary BOOLEAN NOT NULL DEFAULT FALSE,
    verified BOOLEAN NOT NULL DEFAULT FALSE,
    placeholder_url TEXT,
    expired_url TEXT,
    not_found_url TEXT,
    case_sensitive BOOLEAN NOT NULL DEFAULT FALSE,
    owner_email TEXT NOT NULL DEFAULT '',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS klyro_folders (
    id UUID PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    owner_email TEXT NOT NULL DEFAULT '',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS klyro_tags (
    id UUID PRIMARY KEY,
    name TEXT NOT NULL,
    color TEXT NOT NULL DEFAULT 'rose',
    owner_email TEXT NOT NULL DEFAULT '',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_klyro_tags_name_lower
    ON klyro_tags (lower(name));

CREATE TABLE IF NOT EXISTS klyro_utm_templates (
    id UUID PRIMARY KEY,
    name TEXT NOT NULL,
    utm_source TEXT,
    utm_medium TEXT,
    utm_campaign TEXT,
    utm_term TEXT,
    utm_content TEXT,
    utm_ref TEXT,
    owner_email TEXT NOT NULL DEFAULT '',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS klyro_links (
    id UUID PRIMARY KEY,
    domain_id UUID REFERENCES klyro_domains(id) ON DELETE SET NULL,
    domain TEXT NOT NULL,
    key TEXT NOT NULL,
    url TEXT NOT NULL,
    title TEXT,
    description TEXT,
    image TEXT,
    video TEXT,
    proxy BOOLEAN NOT NULL DEFAULT FALSE,
    rewrite BOOLEAN NOT NULL DEFAULT FALSE,
    do_index BOOLEAN NOT NULL DEFAULT FALSE,
    archived BOOLEAN NOT NULL DEFAULT FALSE,
    disabled_at TIMESTAMPTZ,
    expires_at TIMESTAMPTZ,
    expired_url TEXT,
    password_hash TEXT,
    ios_url TEXT,
    android_url TEXT,
    geo_json JSONB,
    test_variants JSONB,
    test_completed_at TIMESTAMPTZ,
    utm_source TEXT,
    utm_medium TEXT,
    utm_campaign TEXT,
    utm_term TEXT,
    utm_content TEXT,
    utm_ref TEXT,
    comments TEXT,
    public_stats BOOLEAN NOT NULL DEFAULT FALSE,
    external_id TEXT,
    folder_id UUID REFERENCES klyro_folders(id) ON DELETE SET NULL,
    owner_email TEXT NOT NULL DEFAULT '',
    clicks BIGINT NOT NULL DEFAULT 0,
    last_clicked_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uq_klyro_links_domain_key UNIQUE (domain, key)
);

CREATE INDEX IF NOT EXISTS idx_klyro_links_domain_key
    ON klyro_links (domain, key);
CREATE INDEX IF NOT EXISTS idx_klyro_links_archived_created
    ON klyro_links (archived, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_klyro_links_folder
    ON klyro_links (folder_id);
CREATE INDEX IF NOT EXISTS idx_klyro_links_clicks
    ON klyro_links (clicks DESC);

CREATE TABLE IF NOT EXISTS klyro_link_tags (
    link_id UUID NOT NULL REFERENCES klyro_links(id) ON DELETE CASCADE,
    tag_id UUID NOT NULL REFERENCES klyro_tags(id) ON DELETE CASCADE,
    PRIMARY KEY (link_id, tag_id)
);

CREATE TABLE IF NOT EXISTS klyro_clicks (
    id BIGSERIAL PRIMARY KEY,
    link_id UUID NOT NULL REFERENCES klyro_links(id) ON DELETE CASCADE,
    domain TEXT NOT NULL,
    key TEXT NOT NULL,
    clicked_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    ip_hash TEXT NOT NULL,
    country TEXT,
    region TEXT,
    city TEXT,
    asn TEXT,
    isp TEXT,
    device TEXT NOT NULL DEFAULT 'unknown',
    os TEXT NOT NULL DEFAULT 'unknown',
    browser TEXT NOT NULL DEFAULT 'unknown',
    referer TEXT,
    referer_domain TEXT,
    utm_source TEXT,
    utm_medium TEXT,
    utm_campaign TEXT,
    is_qr BOOLEAN NOT NULL DEFAULT FALSE,
    is_bot BOOLEAN NOT NULL DEFAULT FALSE,
    target_url TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_klyro_clicks_link_time
    ON klyro_clicks (link_id, clicked_at DESC);
CREATE INDEX IF NOT EXISTS idx_klyro_clicks_time
    ON klyro_clicks (clicked_at DESC);
CREATE INDEX IF NOT EXISTS idx_klyro_clicks_country
    ON klyro_clicks (country);
CREATE INDEX IF NOT EXISTS idx_klyro_clicks_referer_domain
    ON klyro_clicks (referer_domain);

CREATE TABLE IF NOT EXISTS klyro_api_keys (
    id UUID PRIMARY KEY,
    name TEXT NOT NULL,
    key_prefix TEXT NOT NULL,
    key_hash TEXT NOT NULL UNIQUE,
    scopes TEXT[] NOT NULL DEFAULT ARRAY['links:read', 'links:write', 'analytics:read'],
    owner_email TEXT NOT NULL DEFAULT '',
    last_used_at TIMESTAMPTZ,
    expires_at TIMESTAMPTZ,
    revoked_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS klyro_webhooks (
    id UUID PRIMARY KEY,
    name TEXT NOT NULL,
    url TEXT NOT NULL,
    secret TEXT NOT NULL,
    events TEXT[] NOT NULL DEFAULT ARRAY['link.created', 'link.updated', 'link.deleted'],
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    owner_email TEXT NOT NULL DEFAULT '',
    last_status INT,
    last_error TEXT,
    last_triggered_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
