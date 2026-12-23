// Pulsar API client. devise_token_auth headers persisted in localStorage.
export type Session = { "access-token": string; client: string; uid: string; expiry?: string };

const KEY = "pulsar.session";

export function getSession(): Session | null {
  try {
    const s = JSON.parse(localStorage.getItem(KEY) ?? "null");
    return s && s["access-token"] ? s : null;
  } catch {
    return null;
  }
}

export function clearSession() {
  invalidateProfileCache();
  invalidateAccountCaches();
  localStorage.removeItem(KEY);
}

let profileCache: { token: string; value?: Profile; promise?: Promise<Profile>; expiresAt: number } | null = null;
const acctCache = new Map<string, { token: string; value?: unknown; promise?: Promise<unknown>; expiresAt: number }>();

export function invalidateProfileCache() {
  profileCache = null;
}

export function invalidateAccountCaches() {
  acctCache.clear();
}

function cachedAcctFetch<T>(key: string, fetcher: () => Promise<T>, force = false): Promise<T> {
  const token = getSession()?.["access-token"] ?? "";
  const now = Date.now();
  const entry = acctCache.get(key);
  if (!force && entry && entry.token === token) {
    if (entry.value !== undefined && entry.expiresAt > now) return Promise.resolve(entry.value as T);
    if (entry.promise) return entry.promise as Promise<T>;
  }
  const promise = fetcher()
    .then((val) => {
      acctCache.set(key, { token, value: val, expiresAt: Date.now() + 10_000 });
      return val;
    })
    .catch((err) => {
      if (acctCache.get(key)?.promise === promise) acctCache.delete(key);
      throw err;
    });
  acctCache.set(key, { token, promise, expiresAt: now + 10_000 });
  return promise;
}

export function getInboxes(accountId: number, force = false): Promise<Inbox[]> {
  return cachedAcctFetch(
    `inboxes:${accountId}`,
    async () => {
      const r = await api<Inbox[] | { payload: Inbox[] }>(`${acct(accountId)}/inboxes`);
      return Array.isArray(r) ? r : r?.payload ?? [];
    },
    force
  );
}

export function getLabels(accountId: number, force = false): Promise<Label[]> {
  return cachedAcctFetch(
    `labels:${accountId}`,
    async () => {
      const r = await api<Label[] | { payload: Label[] }>(`${acct(accountId)}/labels`);
      return Array.isArray(r) ? r : r?.payload ?? [];
    },
    force
  );
}

export function getTeams(accountId: number, force = false): Promise<Team[]> {
  return cachedAcctFetch(
    `teams:${accountId}`,
    async () => {
      const r = await api<Team[] | { payload: Team[] }>(`${acct(accountId)}/teams`);
      return Array.isArray(r) ? r : r?.payload ?? [];
    },
    force
  );
}

export async function getProfile(force = false): Promise<Profile> {
  const s = getSession();
  const token = s?.["access-token"] ?? "";
  const now = Date.now();
  if (!force && profileCache && profileCache.token === token) {
    if (profileCache.value && profileCache.expiresAt > now) return profileCache.value;
    if (profileCache.promise) return profileCache.promise;
  }
  const promise = api<Profile>("/api/v1/profile")
    .then((p) => {
      profileCache = { token, value: p, expiresAt: Date.now() + 5000 };
      return p;
    })
    .catch((err) => {
      if (profileCache?.promise === promise) profileCache = null;
      throw err;
    });
  profileCache = { token, promise, expiresAt: now + 5000 };
  return promise;
}

export class ApiError extends Error {
  constructor(public status: number, message: string, public body?: unknown) {
    super(message);
  }
}

function errorMessage(body: unknown, status: number): string {
  if (body && typeof body === "object") {
    const b = body as { error?: string; message?: string; errors?: string[] };
    if (b.errors?.length) return b.errors.join(", ");
    if (b.error) return b.error;
    if (b.message) return b.message;
  }
  return `Request failed (${status})`;
}

export async function api<T = any>(path: string, init: RequestInit & { json?: unknown } = {}): Promise<T> {
  const headers = new Headers(init.headers);
  const s = getSession();
  if (s) {
    headers.set("access-token", s["access-token"]);
    headers.set("client", s.client);
    headers.set("uid", s.uid);
  }
  let body = init.body;
  if (init.json !== undefined) {
    headers.set("content-type", "application/json");
    body = JSON.stringify(init.json);
  }
  const res = await fetch(path, { ...init, headers, body });
  const text = await res.text();
  const data = text ? JSON.parse(text) : null;
  if (res.status === 401 && path !== "/auth/sign_in") {
    clearSession();
    if (!location.pathname.endsWith("/login")) location.assign("/master/auth/login");
  }
  if (!res.ok) throw new ApiError(res.status, errorMessage(data, res.status), data);
  if (init.method && init.method.toUpperCase() !== "GET" && /\/(inboxes|labels|teams)(\/|$|\?)/.test(path)) {
    invalidateAccountCaches();
  }
  return data as T;
}

export async function signIn(email: string, password: string) {
  const res = await fetch("/auth/sign_in", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ email, password }),
  });
  return authResponse(res);
}

export async function authResponse(res: Response) {
  const data = await res.json().catch(() => null);
  if (!res.ok) throw new ApiError(res.status, errorMessage(data, res.status));
  const h = res.headers;
  const session: Session = {
    "access-token": h.get("access-token") ?? "",
    client: h.get("client") ?? "",
    uid: h.get("uid") ?? "",
    expiry: h.get("expiry") ?? undefined,
  };
  localStorage.setItem(KEY, JSON.stringify(session));
  invalidateProfileCache();
  invalidateAccountCaches();
  return data.data as Profile;
}

export type SyncSaturnResult = {
  synced: boolean;
  is_superadmin?: boolean;
  apps?: { pulsar: boolean; saturn: boolean; mercury: boolean; venus: boolean };
  default_path?: string;
};

export async function syncSaturnSession(): Promise<SyncSaturnResult> {
  try {
    const data = await api<SyncSaturnResult>("/api/v1/orbit/auth/sync_saturn", {
      method: "POST",
      credentials: "include",
    });
    return { ...data, synced: true };
  } catch {
    // non-fatal if Saturn user is disabled or unavailable
    return { synced: false };
  }
}

export async function exchangeSaturnSession(): Promise<Profile | null> {
  try {
    const res = await fetch("/api/v1/orbit/auth/exchange_saturn", {
      method: "POST",
      credentials: "include",
    });
    if (!res.ok) return null;
    return await authResponse(res);
  } catch {
    return null;
  }
}

export async function signOut() {
  await Promise.all([
    api("/auth/sign_out", { method: "DELETE" }).catch(() => {}),
    fetch("/api/v1/orbit/auth/sign_out", { method: "POST", credentials: "include" }).catch(() => {}),
  ]);
  clearSession();
}

// ---------- types (subset of the Chatwoot payloads Pulsar returns) ----------

export type Account = {
  id: number;
  name: string;
  role: "administrator" | "agent";
  availability: string;
  availability_status?: string;
};
export type Profile = {
  id: number;
  name: string;
  available_name: string;
  email: string;
  avatar_url: string;
  pubsub_token: string;
  account_id: number;
  type?: string | null;
  role?: string;
  ui_settings?: Record<string, unknown>;
  accounts: Account[];
};
export type Contact = {
  id: number;
  name: string | null;
  email: string | null;
  phone_number: string | null;
  identifier?: string | null;
  thumbnail?: string;
  availability_status?: string;
  created_at?: number;
  last_activity_at?: number | null;
  custom_attributes?: Record<string, unknown>;
  additional_attributes?: Record<string, unknown>;
};
export type Agent = {
  id: number;
  name: string;
  available_name: string;
  email: string;
  role: string;
  availability_status: string;
  thumbnail?: string;
};
export type Attachment = { id: number; file_type: string; data_url: string; thumb_url: string; extension: string | null; file_size: number; coordinates_lat?: number | null; coordinates_long?: number | null; fallback_title?: string | null; meta?: { first_name?: string; last_name?: string; firstName?: string; lastName?: string; is_contact_info_response?: boolean } | null };
export type Message = {
  id: number;
  content: string | null;
  message_type: 0 | 1 | 2 | 3;
  private: boolean;
  created_at: number;
  conversation_id: number;
  sender?: { id: number; name: string; type: "user" | "contact"; thumbnail?: string };
  attachments?: Attachment[];
  echo_id?: string;
  source_id?: string | null;
  content_type?: string;
  status?: string;
  content_attributes?: {
    deleted?: boolean;
    in_reply_to?: number | null;
    email?: { subject?: string; from?: string[]; to?: string[]; cc?: string[]; bcc?: string[]; html_content?: { full?: string } };
    in_reply_to_external_id?: string | null;
    is_reaction?: boolean;
    items?: Array<{ title: string; value?: string }>;
    button_label?: string;
    is_unsupported?: boolean;
    external_error?: string | null;
  };
  external_error?: string | null;
};
export type Conversation = {
  id: number;
  inbox_id: number;
  status: "open" | "resolved" | "pending" | "snoozed";
  priority: string | null;
  labels: string[];
  unread_count: number;
  timestamp: number;
  created_at?: number;
  snoozed_until?: number | null;
  muted?: boolean;
  can_reply?: boolean;
  /** Epoch seconds when the 24-hour reply window closes (WhatsApp, Facebook, Instagram). */
  messaging_window_ends_at?: number | null;
  additional_attributes?: Record<string, unknown>;
  custom_attributes?: Record<string, unknown>;
  messages: Message[];
  last_non_activity_message: Message | null;
  meta: {
    sender: Contact;
    assignee?: Agent;
    team?: { id: number; name: string };
    channel?: string;
    hmac_verified?: boolean;
    participant_ids?: number[];
  };
};
export type Inbox = {
  id: number;
  name: string;
  channel_type: string;
  provider?: string | null;
  medium?: string;
  website_token?: string;
  web_widget_script?: string;
};
export type Label = { id: number; title: string; description: string | null; color: string; show_on_sidebar: boolean | null };
export type Team = { id: number; name: string; description: string | null };
export type CannedFile = {
  signed_id: string;
  filename: string;
  content_type: string | null;
  byte_size: number;
  file_url: string;
};
export type Canned = { id: number; short_code: string; content: string; visibility?: "shared" | "personal"; files?: CannedFile[] };

export const acct = (id: string | number) => `/api/v1/accounts/${id}`;
