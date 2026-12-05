const TOKEN_KEY = "venus.token";

export function getToken(): string | null {
  if (typeof window === "undefined") return null;
  return localStorage.getItem(TOKEN_KEY);
}

export function setToken(token: string | null) {
  if (typeof window === "undefined") return;
  if (token) {
    localStorage.setItem(TOKEN_KEY, token);
  } else {
    localStorage.removeItem(TOKEN_KEY);
  }
}

export class ApiClientError extends Error {
  status: number;
  code?: string;
  constructor(status: number, message: string, code?: string) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

export async function apiFetch<T = unknown>(
  path: string,
  options: {
    method?: string;
    body?: unknown;
    query?: Record<string, string | number | boolean | undefined | null>;
    shareToken?: string | null;
    skipAuthRedirect?: boolean;
  } = {},
): Promise<T> {
  const apiPath = path.startsWith("/api/v1/orbit/")
    ? path
    : path.startsWith("/api/")
      ? `/apps/venus${path}`
      : path;
  const url = new URL(apiPath, typeof window !== "undefined" ? window.location.origin : "http://127.0.0.1:3000");
  if (options.query) {
    for (const [k, v] of Object.entries(options.query)) {
      if (v !== undefined && v !== null && v !== "") {
        url.searchParams.set(k, String(v));
      }
    }
  }

  const headers: Record<string, string> = {};
  if (options.shareToken) {
    headers["x-umami-share-token"] = options.shareToken;
    headers["x-umami-share-context"] = "1";
  } else {
    const token = getToken();
    if (token) {
      headers["Authorization"] = `Bearer ${token}`;
    }
  }
  if (options.body !== undefined) {
    headers["Content-Type"] = "application/json";
  }

  const res = await fetch(url.pathname + url.search, {
    method: options.method ?? (options.body !== undefined ? "POST" : "GET"),
    headers,
    body: options.body !== undefined ? JSON.stringify(options.body) : undefined,
  });

  const text = await res.text();
  let parsed: Record<string, unknown> | null = null;
  try {
    parsed = text ? (JSON.parse(text) as Record<string, unknown>) : null;
  } catch {
    parsed = null;
  }

  if (!res.ok) {
    const errObj = (parsed?.error ?? parsed) as { message?: string; code?: string } | undefined;
    if (
      res.status === 401 &&
      !options.skipAuthRedirect &&
      typeof window !== "undefined" &&
      !options.shareToken &&
      !window.location.pathname.startsWith("/apps/venus/login") &&
      !window.location.pathname.startsWith("/apps/venus/share/")
    ) {
      setToken(null);
      window.location.assign("/master/auth/login?next=%2Fapps%2Fvenus%2F");
    }
    throw new ApiClientError(
      res.status,
      errObj?.message || res.statusText || "Request failed",
      errObj?.code,
    );
  }

  return (parsed as T) ?? ({} as T);
}
