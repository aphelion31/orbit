import { createContext, useCallback, useContext, useEffect, useState } from "react";
import { apiFetch, getToken, setToken } from "./api";

export interface AuthUser {
  id: string;
  username: string;
  role: string;
  isAdmin: boolean;
  hasDefaultPassword?: boolean;
  authType?: string;
}

export interface LoginResult {
  requiresTwoFactor?: boolean;
  tempToken?: string;
  token?: string;
  user?: AuthUser;
}

interface AuthContextValue {
  user: AuthUser | null;
  loading: boolean;
  refresh: () => Promise<void>;
  login: (username: string, password: string) => Promise<LoginResult>;
  verifyTwoFactor: (tempToken: string, code: string) => Promise<void>;
  logout: () => void;
}

const AuthContext = createContext<AuthContextValue | null>(null);

export function AuthProvider({ children }: { children: React.ReactNode }) {
  const [user, setUser] = useState<AuthUser | null>(null);
  const [loading, setLoading] = useState(true);

  const exchangeOrbitSso = useCallback(async (): Promise<AuthUser | null> => {
    try {
      const res = await fetch("/api/v1/orbit/auth/exchange_venus", {
        method: "POST",
        credentials: "include",
        cache: "no-store",
      });
      if (!res.ok) return null;
      const data = (await res.json()) as { token?: string; user?: AuthUser };
      if (!data.token) return null;
      setToken(data.token);
      if (data.user) {
        setUser(data.user);
        return data.user;
      }
      const me = await apiFetch<AuthUser>("/api/auth/verify", {
        method: "POST",
        skipAuthRedirect: true,
      });
      setUser(me);
      return me;
    } catch {
      return null;
    }
  }, []);

  const refresh = useCallback(async () => {
    const token = getToken();
    if (token) {
      try {
        const me = await apiFetch<AuthUser>("/api/auth/verify", {
          method: "POST",
          skipAuthRedirect: true,
        });
        setUser(me);
        setLoading(false);
        return;
      } catch {
        setToken(null);
      }
    }
    const ssoUser = await exchangeOrbitSso();
    if (!ssoUser) {
      setUser(null);
    }
    setLoading(false);
  }, [exchangeOrbitSso]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const login = useCallback(async (username: string, password: string) => {
    const res = await apiFetch<LoginResult>("/api/auth/login", {
      method: "POST",
      body: { username, password },
    });
    if (res.token) {
      setToken(res.token);
      if (res.user) {
        setUser(res.user);
      } else {
        await refresh();
      }
    }
    return res;
  }, [refresh]);

  const verifyTwoFactor = useCallback(
    async (tempToken: string, code: string) => {
      const res = await apiFetch<{ token: string; user: AuthUser }>("/api/2fa/verify", {
        method: "POST",
        body: { tempToken, code },
      });
      setToken(res.token);
      setUser(res.user);
    },
    [],
  );

  const logout = useCallback(() => {
    const reqs: Promise<unknown>[] = [
      apiFetch("/api/auth/logout", { method: "POST", skipAuthRedirect: true }).catch(() => {}),
      fetch("/api/v1/orbit/auth/sign_out", { method: "POST", credentials: "include" }).catch(() => {}),
    ];
    try {
      const raw = localStorage.getItem("pulsar.session");
      if (raw) {
        const s = JSON.parse(raw) as Record<string, string>;
        if (s && s["access-token"] && s.client && s.uid) {
          reqs.push(
            fetch("/auth/sign_out", {
              method: "DELETE",
              headers: {
                "access-token": s["access-token"],
                client: s.client,
                uid: s.uid,
              },
            }).catch(() => {}),
          );
        }
      }
      localStorage.removeItem("pulsar.session");
    } catch {
      // ignore storage errors
    }
    setToken(null);
    setUser(null);
    void Promise.all(reqs).finally(() => {
      window.location.assign("/master/auth/login");
    });
  }, []);

  return (
    <AuthContext.Provider value={{ user, loading, refresh, login, verifyTwoFactor, logout }}>
      {children}
    </AuthContext.Provider>
  );
}

export function useAuth() {
  const ctx = useContext(AuthContext);
  if (!ctx) throw new Error("useAuth must be used inside AuthProvider");
  return ctx;
}
