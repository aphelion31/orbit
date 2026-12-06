export interface KlyroTag {
  id: string;
  name: string;
  color: string;
  link_count?: number;
}

export interface KlyroFolder {
  id: string;
  name: string;
  description: string;
  link_count?: number;
}

export interface KlyroDomain {
  id: string;
  slug: string;
  is_primary: boolean;
  verified: boolean;
  placeholder_url: string | null;
  expired_url: string | null;
  not_found_url: string | null;
  case_sensitive: boolean;
  link_count?: number;
  created_at?: string;
}

export interface KlyroUtmTemplate {
  id: string;
  name: string;
  utm_source: string | null;
  utm_medium: string | null;
  utm_campaign: string | null;
  utm_term: string | null;
  utm_content: string | null;
  utm_ref: string | null;
}

export interface TestVariant {
  url: string;
  percentage: number;
}

export interface KlyroLink {
  id: string;
  domain_id: string | null;
  domain: string;
  key: string;
  short_link: string;
  url: string;
  title: string | null;
  description: string | null;
  image: string | null;
  video: string | null;
  proxy: boolean;
  rewrite: boolean;
  do_index: boolean;
  archived: boolean;
  disabled: boolean;
  disabled_at: string | null;
  expires_at: string | null;
  expired_url: string | null;
  has_password: boolean;
  ios_url: string | null;
  android_url: string | null;
  geo_json: Record<string, string> | null;
  test_variants: TestVariant[] | null;
  test_completed_at: string | null;
  utm_source: string | null;
  utm_medium: string | null;
  utm_campaign: string | null;
  utm_term: string | null;
  utm_content: string | null;
  utm_ref: string | null;
  comments: string | null;
  public_stats: boolean;
  external_id: string | null;
  folder_id: string | null;
  owner_email: string;
  clicks: number;
  last_clicked_at: string | null;
  created_at: string;
  updated_at: string;
  tags: KlyroTag[];
}

export interface KlyroMe {
  email: string;
  auth_via: string;
  version: string;
  default_domain: string;
  short_domains: string[];
  veyra_configured: boolean;
}

export interface AnalyticsSummary {
  range: string;
  clicks: number;
  unique_visitors: number;
  qr_scans: number;
  bot_clicks: number;
  total_links: number;
  active_links: number;
}

export interface TimeseriesPoint {
  bucket: string;
  clicks: number;
  unique_visitors: number;
  qr_scans: number;
}

export interface BreakdownItem {
  label: string;
  clicks: number;
  unique_visitors: number;
}

export interface ClickEvent {
  id: number;
  link_id: string;
  domain: string;
  key: string;
  clicked_at: string;
  country: string | null;
  region: string | null;
  city: string | null;
  asn: string | null;
  isp: string | null;
  device: string;
  os: string;
  browser: string;
  referer_domain: string | null;
  utm_source: string | null;
  utm_medium: string | null;
  utm_campaign: string | null;
  is_qr: boolean;
  is_bot: boolean;
  target_url: string;
}

export interface ApiKeyItem {
  id: string;
  name: string;
  key_prefix: string;
  scopes: string[];
  owner_email: string;
  last_used_at: string | null;
  expires_at: string | null;
  revoked_at: string | null;
  created_at: string;
}

export interface WebhookItem {
  id: string;
  name: string;
  url: string;
  events: string[];
  enabled: boolean;
  secret_preview?: string;
  secret?: string;
  last_status: number | null;
  last_error: string | null;
  last_triggered_at: string | null;
  created_at: string;
}
