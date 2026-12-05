import { useCallback, useEffect, useState, type FormEvent } from "react";
import { Key, Plus, ShieldCheck, Trash2 } from "lucide-react";
import { apiFetch, setToken } from "~/lib/api";
import { useAuth } from "~/lib/auth";
import { formatDateTime } from "~/lib/format";
import {
  DEFAULT_VENUS_THEME,
  VENUS_THEME_PRESETS,
  getVenusTheme,
  normalizeHex,
  resetVenusTheme,
  saveVenusThemeToServer,
  setVenusTheme,
  type OrbitRadius,
  type OrbitThemeMode,
  type VenusThemeConfig,
} from "~/lib/theme";

interface ApiKeyRow {
  id: string;
  name: string;
  prefix?: string;
  createdAt?: string;
}

export default function SettingsRoute() {
  const { user, refresh } = useAuth();
  const [themeCfg, setThemeCfg] = useState<VenusThemeConfig>(DEFAULT_VENUS_THEME);
  const [hexInput, setHexInput] = useState(DEFAULT_VENUS_THEME.primary);
  const [themeMsg, setThemeMsg] = useState<string | null>(null);
  const [savingTheme, setSavingTheme] = useState(false);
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
    const cur = getVenusTheme();
    setThemeCfg(cur);
    setHexInput(cur.primary);
    void load();
  }, [load]);

  function updateThemeDraft(patch: Partial<VenusThemeConfig>) {
    const next = setVenusTheme(patch);
    setThemeCfg(next);
    setHexInput(next.primary);
    setThemeMsg(null);
  }

  async function onSaveTheme() {
    setSavingTheme(true);
    setThemeMsg(null);
    try {
      const saved = await saveVenusThemeToServer(themeCfg);
      setThemeCfg(saved);
      setHexInput(saved.primary);
      setThemeMsg("Saved Venus theme");
    } catch (err) {
      setThemeMsg(err instanceof Error ? `Save failed: ${err.message}` : "Save failed");
    } finally {
      setSavingTheme(false);
    }
  }

  async function onResetTheme() {
    setSavingTheme(true);
    setThemeMsg(null);
    try {
      const reset = await resetVenusTheme();
      setThemeCfg(reset);
      setHexInput(reset.primary);
      setThemeMsg("Reset to Venus Gold (#C89228)");
    } finally {
      setSavingTheme(false);
    }
  }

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

      <div className="venus-card space-y-4 p-5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="text-sm font-bold">Venus Theme</h2>
            <p className="text-xs text-[var(--ink-muted)]">
              Default: Venus Gold (#C89228). Customize independent of other Orbit apps.
            </p>
          </div>
          {themeMsg && <span className="text-xs font-medium text-[var(--ink-secondary)]">{themeMsg}</span>}
        </div>

        <div className="flex flex-wrap gap-2">
          {(
            [
              ["light", "Light"],
              ["dark", "Dark"],
              ["auto", "System"],
            ] as [OrbitThemeMode, string][]
          ).map(([m, label]) => (
            <button
              key={m}
              type="button"
              onClick={() => updateThemeDraft({ mode: m })}
              className={`rounded-lg border px-3.5 py-1.5 text-xs font-semibold ${
                themeCfg.mode === m
                  ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--ink-primary)]"
                  : "border-[var(--border-subtle)] text-[var(--ink-secondary)]"
              }`}
            >
              {label}
            </button>
          ))}
        </div>

        <div>
          <div className="mb-2 text-xs font-semibold text-[var(--ink-secondary)]">Color Presets</div>
          <div className="flex flex-wrap gap-2">
            {VENUS_THEME_PRESETS.map((p) => {
              const active = themeCfg.preset === p.id && themeCfg.primary.toUpperCase() === p.primary;
              return (
                <button
                  key={p.id}
                  type="button"
                  onClick={() => updateThemeDraft({ preset: p.id, primary: p.primary, surface: p.surface })}
                  className={`inline-flex items-center gap-2 rounded-lg border px-2.5 py-1.5 text-xs font-medium ${
                    active
                      ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--ink-primary)]"
                      : "border-[var(--border-subtle)] text-[var(--ink-secondary)]"
                  }`}
                >
                  <span className="h-3 w-3 rounded-full" style={{ backgroundColor: p.primary }} />
                  {p.label}
                </button>
              );
            })}
          </div>
        </div>

        <div className="grid gap-3 sm:grid-cols-3">
          <label className="space-y-1 text-xs">
            <span className="font-semibold text-[var(--ink-secondary)]">Primary Hex</span>
            <div className="flex items-center gap-2">
              <input
                type="color"
                value={themeCfg.primary}
                onChange={(e) =>
                  updateThemeDraft({ preset: "custom", primary: e.target.value.toUpperCase() })
                }
                className="h-8 w-10 cursor-pointer rounded border border-[var(--border-subtle)] bg-transparent p-0.5"
              />
              <input
                type="text"
                value={hexInput}
                onChange={(e) => {
                  const val = e.target.value;
                  setHexInput(val);
                  const n = normalizeHex(val);
                  if (n) updateThemeDraft({ preset: "custom", primary: n });
                }}
                placeholder="#C89228"
                className="venus-input w-full px-2.5 py-1.5 font-mono text-xs"
              />
            </div>
          </label>

          <label className="space-y-1 text-xs">
            <span className="font-semibold text-[var(--ink-secondary)]">Light Surface Tint</span>
            <div className="flex items-center gap-2">
              <input
                type="color"
                value={themeCfg.surface || "#FAF7F1"}
                onChange={(e) =>
                  updateThemeDraft({ surface: e.target.value.toUpperCase() })
                }
                className="h-8 w-10 cursor-pointer rounded border border-[var(--border-subtle)] bg-transparent p-0.5"
              />
              <button
                type="button"
                onClick={() => updateThemeDraft({ surface: "" })}
                className="rounded-lg border border-[var(--border-subtle)] px-2.5 py-1.5 text-xs text-[var(--ink-secondary)]"
              >
                {themeCfg.surface ? "Clear" : "Default"}
              </button>
            </div>
          </label>

          <div className="space-y-1 text-xs">
            <span className="font-semibold text-[var(--ink-secondary)]">Corner Radius</span>
            <div className="flex gap-1.5">
              {(
                [
                  ["sm", "Sharp"],
                  ["md", "Default"],
                  ["lg", "Rounded"],
                ] as [OrbitRadius, string][]
              ).map(([r, label]) => (
                <button
                  key={r}
                  type="button"
                  onClick={() => updateThemeDraft({ radius: r })}
                  className={`flex-1 rounded-lg border px-2 py-1.5 text-xs font-medium ${
                    themeCfg.radius === r
                      ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--ink-primary)]"
                      : "border-[var(--border-subtle)] text-[var(--ink-secondary)]"
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-end gap-2 border-t border-[var(--border-subtle)] pt-3">
          <button
            type="button"
            disabled={savingTheme}
            onClick={() => void onResetTheme()}
            className="rounded-lg border border-[var(--border-subtle)] px-3 py-1.5 text-xs font-semibold text-[var(--ink-secondary)] hover:bg-[var(--bg-muted)] disabled:opacity-50"
          >
            Reset to Venus Gold
          </button>
          <button
            type="button"
            disabled={savingTheme}
            onClick={() => void onSaveTheme()}
            className="venus-btn-primary rounded-lg px-4 py-1.5 text-xs disabled:opacity-50"
          >
            {savingTheme ? "Saving…" : "Save Theme"}
          </button>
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
