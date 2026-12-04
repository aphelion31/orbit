import { useCallback, useEffect, useState, type FormEvent } from "react";
import { Key, Plus, ShieldCheck, Trash2 } from "lucide-react";
import { apiFetch, setToken } from "~/lib/api";
import { useAuth } from "~/lib/auth";
import { formatDateTime } from "~/lib/format";
import { getTheme, setTheme, type ThemeMode } from "~/lib/theme";

interface ApiKeyRow {
  id: string;
  name: string;
  prefix?: string;
  createdAt?: string;
}

export default function SettingsRoute() {
  const { user, refresh } = useAuth();
  const [theme, setThemeState] = useState<ThemeMode>("light");
  const [currPass, setCurrPass] = useState("");
  const [newPass, setNewPass] = useState("");
  const [passMsg, setPassMsg] = useState<string | null>(null);

  const [keys, setKeys] = useState<ApiKeyRow[]>([]);
  const [keyName, setKeyName] = useState("");
  const [createdKey, setCreatedKey] = useState<string | null>(null);

  const [twoFaEnabled, setTwoFaEnabled] = useState(false);

  const load = useCallback(async () => {
    const [k, tf] = await Promise.all([
      apiFetch<ApiKeyRow[]>("/api/me/api-keys").catch(() => []),
      apiFetch<{ isEnabled: boolean }>("/api/2fa/status").catch(() => ({ isEnabled: false })),
    ]);
    setKeys(Array.isArray(k) ? k : []);
    setTwoFaEnabled(Boolean(tf.isEnabled));
  }, []);

  useEffect(() => {
    setThemeState(getTheme());
    void load();
  }, [load]);

  async function onChangePassword(e: FormEvent) {
    e.preventDefault();
    const res = await apiFetch<{ token?: string }>("/api/me/password", {
      method: "POST",
      body: { currentPassword: currPass, newPassword: newPass },
    });
    if (res.token) setToken(res.token);
    setCurrPass("");
    setNewPass("");
    setPassMsg("Password updated");
    await refresh();
  }

  async function onCreateKey(e: FormEvent) {
    e.preventDefault();
    const res = await apiFetch<{ key: string }>("/api/me/api-keys", {
      method: "POST",
      body: { name: keyName },
    });
    setCreatedKey(res.key);
    setKeyName("");
    await load();
  }

  async function onDeleteKey(id: string) {
    await apiFetch(`/api/me/api-keys/${id}`, { method: "DELETE" });
    await load();
  }

  return (
    <div className="max-w-3xl space-y-6">
      <div>
        <h1 className="text-2xl font-bold tracking-tight">Profile & Settings</h1>
        <p className="text-xs text-[var(--ink-muted)]">
          Account: <strong>{user?.username}</strong> ({user?.role})
        </p>
      </div>

      <div className="venus-card p-5">
        <h2 className="mb-3 text-sm font-bold">Appearance</h2>
        <div className="flex gap-2">
          {(["light", "dark"] as const).map((m) => (
            <button
              key={m}
              type="button"
              onClick={() => {
                setTheme(m);
                setThemeState(m);
              }}
              className={`rounded-lg border px-4 py-2 text-xs font-semibold capitalize ${
                theme === m
                  ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--ink-primary)]"
                  : "border-[var(--border-subtle)] text-[var(--ink-secondary)]"
              }`}
            >
              {m === "light" ? "Ivory & Gold (Light)" : "Obsidian & Gold (Dark)"}
            </button>
          ))}
        </div>
      </div>

      <form onSubmit={onChangePassword} className="venus-card space-y-3 p-5">
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-bold">Change Password</h2>
          <span className="inline-flex items-center gap-1 text-xs text-[var(--ink-muted)]">
            <ShieldCheck className="h-3.5 w-3.5 text-[var(--accent)]" />
            2FA {twoFaEnabled ? "Enabled" : "Disabled"}
          </span>
        </div>
        <div className="grid gap-3 sm:grid-cols-2">
          <input
            type="password"
            required
            value={currPass}
            onChange={(e) => setCurrPass(e.target.value)}
            placeholder="Current password"
            className="venus-input px-3 py-2 text-xs"
          />
          <input
            type="password"
            required
            value={newPass}
            onChange={(e) => setNewPass(e.target.value)}
            placeholder="New password (8+ chars)"
            className="venus-input px-3 py-2 text-xs"
          />
        </div>
        <div className="flex items-center gap-3">
          <button type="submit" className="venus-btn-primary rounded-lg px-4 py-2 text-xs">
            Update password
          </button>
          {passMsg && <span className="text-xs text-[var(--positive)]">{passMsg}</span>}
        </div>
      </form>

      <div className="venus-card space-y-4 p-5">
        <h2 className="flex items-center gap-2 text-sm font-bold">
          <Key className="h-4 w-4 text-[var(--accent)]" />
          API Keys
        </h2>
        <form onSubmit={onCreateKey} className="flex gap-2">
          <input required value={keyName} onChange={(e) => setKeyName(e.target.value)} placeholder="Key label (e.g. CI Deploy)" className="venus-input flex-1 px-3 py-2 text-xs" />
          <button type="submit" className="venus-btn-primary inline-flex items-center gap-1 rounded-lg px-3.5 py-2 text-xs">
            <Plus className="h-3.5 w-3.5" />
            Generate
          </button>
        </form>
        {createdKey && (
          <div className="rounded-lg border border-[var(--accent)] bg-[var(--accent-soft)] p-3 font-mono text-xs">
            Copy once now: <strong>{createdKey}</strong>
          </div>
        )}
        <div className="divide-y divide-[var(--border-subtle)]">
          {keys.map((k) => (
            <div key={k.id} className="flex items-center justify-between py-2 text-xs">
              <div>
                <span className="font-semibold">{k.name}</span>{" "}
                <span className="font-mono text-[var(--ink-muted)]">{k.prefix}</span>
              </div>
              <div className="flex items-center gap-3">
                <span className="text-[var(--ink-muted)]">{formatDateTime(k.createdAt)}</span>
                <button type="button" onClick={() => void onDeleteKey(k.id)} className="text-[var(--ink-muted)] hover:text-[var(--negative)]">
                  <Trash2 className="h-4 w-4" />
                </button>
              </div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
