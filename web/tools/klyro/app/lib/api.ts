import type {
  AnalyticsSummary,
  ApiKeyItem,
  BreakdownItem,
  ClickEvent,
  KlyroDomain,
  KlyroFolder,
  KlyroLink,
  KlyroMe,
  KlyroTag,
  KlyroUtmTemplate,
  TimeseriesPoint,
  WebhookItem,
} from "./types";

const BASE = "/tools/klyro/api/v1";

async function req<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`${BASE}${path}`, {
    credentials: "include",
    ...init,
    headers: {
      ...(init?.body ? { "Content-Type": "application/json" } : {}),
      ...(init?.headers ?? {}),
    },
  });
  if (res.status === 401) {
    const next = encodeURIComponent(window.location.pathname + window.location.search);
    window.location.assign(`/master/auth/login?next=${next}`);
    throw new Error("Unauthorized");
  }
  const text = await res.text();
  const data = text ? JSON.parse(text) : {};
  if (!res.ok) {
    throw new Error(data.error || `Request failed (${res.status})`);
  }
  return data as T;
}

export const klyroApi = {
  me: () => req<KlyroMe>("/me"),

  listLinks: (params: Record<string, string | number | boolean | undefined>) => {
    const sp = new URLSearchParams();
    for (const [k, v] of Object.entries(params)) {
      if (v !== undefined && v !== "") sp.set(k, String(v));
    }
    const qs = sp.toString();
    return req<{ items: KlyroLink[]; total: number; page: number; per_page: number }>(
      `/links${qs ? `?${qs}` : ""}`,
    );
  },
  getLink: (id: string) => req<KlyroLink>(`/links/${id}`),
  createLink: (body: Record<string, unknown>) =>
    req<KlyroLink>("/links", { method: "POST", body: JSON.stringify(body) }),
  bulkCreateLinks: (links: Array<Record<string, unknown>>) =>
    req<{ created: KlyroLink[]; errors: Array<{ index: number; error: string }> }>("/links/bulk", {
      method: "POST",
      body: JSON.stringify({ links }),
    }),
  bulkAction: (body: { ids: string[]; action: string; folder_id?: string; tag_id?: string }) =>
    req<{ affected: number }>("/links/bulk-action", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  updateLink: (id: string, body: Record<string, unknown>) =>
    req<KlyroLink>(`/links/${id}`, { method: "PATCH", body: JSON.stringify(body) }),
  deleteLink: (id: string) => req<{ deleted: boolean }>(`/links/${id}`, { method: "DELETE" }),
  checkExists: (domain: string, key: string) =>
    req<{ exists: boolean; domain: string; key: string }>(
      `/links/exists?domain=${encodeURIComponent(domain)}&key=${encodeURIComponent(key)}`,
    ),
  metatags: (url: string) =>
    req<{ url: string; title: string | null; description: string | null; image: string | null }>(
      `/metatags?url=${encodeURIComponent(url)}`,
    ),
  qrUrl: (url: string, opts?: { fg?: string; bg?: string; size?: number; qrAttr?: boolean }) => {
    const u = new URL(url);
    if (opts?.qrAttr) u.searchParams.set("qr", "1");
    const sp = new URLSearchParams({
      url: u.toString(),
      size: String(opts?.size ?? 320),
      fg: opts?.fg ?? "#131312",
      bg: opts?.bg ?? "#FFFFFF",
    });
    return `${BASE}/qr?${sp.toString()}`;
  },

  analyticsSummary: (range: string, linkId?: string, domain?: string) => {
    const sp = new URLSearchParams({ range });
    if (linkId) sp.set("link_id", linkId);
    if (domain) sp.set("domain", domain);
    return req<AnalyticsSummary>(`/analytics/summary?${sp.toString()}`);
  },
  analyticsTimeseries: (range: string, linkId?: string, domain?: string) => {
    const sp = new URLSearchParams({ range });
    if (linkId) sp.set("link_id", linkId);
    if (domain) sp.set("domain", domain);
    return req<{ range: string; granularity: string; points: TimeseriesPoint[] }>(
      `/analytics/timeseries?${sp.toString()}`,
    );
  },
  analyticsBreakdown: (range: string, groupBy: string, linkId?: string, domain?: string) => {
    const sp = new URLSearchParams({ range, group_by: groupBy, limit: "12" });
    if (linkId) sp.set("link_id", linkId);
    if (domain) sp.set("domain", domain);
    return req<{ items: BreakdownItem[] }>(`/analytics/breakdown?${sp.toString()}`);
  },
  analyticsEvents: (linkId?: string, domain?: string) => {
    const sp = new URLSearchParams({ limit: "60" });
    if (linkId) sp.set("link_id", linkId);
    if (domain) sp.set("domain", domain);
    return req<{ events: ClickEvent[] }>(`/analytics/events?${sp.toString()}`);
  },

  listDomains: () => req<{ items: KlyroDomain[] }>("/domains"),
  createDomain: (body: Record<string, unknown>) =>
    req<KlyroDomain>("/domains", { method: "POST", body: JSON.stringify(body) }),
  updateDomain: (id: string, body: Record<string, unknown>) =>
    req<KlyroDomain>(`/domains/${id}`, { method: "PATCH", body: JSON.stringify(body) }),
  deleteDomain: (id: string) => req<{ deleted: boolean }>(`/domains/${id}`, { method: "DELETE" }),
  verifyDomain: (id: string) =>
    req<{ verified: boolean; resolved_ips: string[] }>(`/domains/${id}/verify`, { method: "POST" }),

  listFolders: () => req<{ items: KlyroFolder[] }>("/folders"),
  createFolder: (body: { name: string; description?: string }) =>
    req<KlyroFolder>("/folders", { method: "POST", body: JSON.stringify(body) }),
  updateFolder: (id: string, body: { name: string; description?: string }) =>
    req<KlyroFolder>(`/folders/${id}`, { method: "PATCH", body: JSON.stringify(body) }),
  deleteFolder: (id: string) => req<{ deleted: boolean }>(`/folders/${id}`, { method: "DELETE" }),

  listTags: () => req<{ items: KlyroTag[] }>("/tags"),
  createTag: (body: { name: string; color: string }) =>
    req<KlyroTag>("/tags", { method: "POST", body: JSON.stringify(body) }),
  updateTag: (id: string, body: { name: string; color: string }) =>
    req<KlyroTag>(`/tags/${id}`, { method: "PATCH", body: JSON.stringify(body) }),
  deleteTag: (id: string) => req<{ deleted: boolean }>(`/tags/${id}`, { method: "DELETE" }),

  listUtmTemplates: () => req<{ items: KlyroUtmTemplate[] }>("/utm-templates"),
  createUtmTemplate: (body: Record<string, unknown>) =>
    req<KlyroUtmTemplate>("/utm-templates", { method: "POST", body: JSON.stringify(body) }),
  deleteUtmTemplate: (id: string) =>
    req<{ deleted: boolean }>(`/utm-templates/${id}`, { method: "DELETE" }),

  listApiKeys: () => req<{ items: ApiKeyItem[] }>("/api-keys"),
  createApiKey: (body: { name: string }) =>
    req<ApiKeyItem & { token: string }>("/api-keys", { method: "POST", body: JSON.stringify(body) }),
  revokeApiKey: (id: string) => req<{ revoked: boolean }>(`/api-keys/${id}`, { method: "PATCH" }),
  deleteApiKey: (id: string) => req<{ deleted: boolean }>(`/api-keys/${id}`, { method: "DELETE" }),

  listWebhooks: () => req<{ items: WebhookItem[] }>("/webhooks"),
  createWebhook: (body: Record<string, unknown>) =>
    req<WebhookItem>("/webhooks", { method: "POST", body: JSON.stringify(body) }),
  updateWebhook: (id: string, body: Record<string, unknown>) =>
    req<WebhookItem>(`/webhooks/${id}`, { method: "PATCH", body: JSON.stringify(body) }),
  deleteWebhook: (id: string) => req<{ deleted: boolean }>(`/webhooks/${id}`, { method: "DELETE" }),
  testWebhook: (id: string) =>
    req<{ status: number | null; error: string | null }>(`/webhooks/${id}/test`, { method: "POST" }),
};

export function tagBadgeStyle(color: string): string {
  switch (color) {
    case "emerald":
      return "bg-emerald-500/10 text-emerald-700 dark:text-emerald-300 border-emerald-500/20";
    case "blue":
      return "bg-blue-500/10 text-blue-700 dark:text-blue-300 border-blue-500/20";
    case "amber":
      return "bg-amber-500/10 text-amber-700 dark:text-amber-300 border-amber-500/20";
    case "purple":
      return "bg-purple-500/10 text-purple-700 dark:text-purple-300 border-purple-500/20";
    case "teal":
      return "bg-teal-500/10 text-teal-700 dark:text-teal-300 border-teal-500/20";
    case "stone":
      return "bg-stone-500/10 text-stone-700 dark:text-stone-300 border-stone-500/20";
    default:
      return "bg-[var(--accent-soft)] text-[var(--accent)] border-[var(--accent)]/20";
  }
}
