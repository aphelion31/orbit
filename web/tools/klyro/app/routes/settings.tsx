import { useCallback, useEffect, useState } from "react";
import { Check, Copy, KeyRound, Plus, Send, Trash2, Webhook } from "lucide-react";
import { klyroApi } from "~/lib/api";
import type { ApiKeyItem, WebhookItem } from "~/lib/types";

const WEBHOOK_EVENTS = ["link.created", "link.updated", "link.deleted", "link.clicked"];

export default function SettingsPage() {
  const [keys, setKeys] = useState<ApiKeyItem[]>([]);
  const [webhooks, setWebhooks] = useState<WebhookItem[]>([]);

  const [keyName, setKeyName] = useState("");
  const [newToken, setNewToken] = useState<string | null>(null);
  const [copiedToken, setCopiedToken] = useState(false);

  const [hookName, setHookName] = useState("");
  const [hookUrl, setHookUrl] = useState("");
  const [hookEvents, setHookEvents] = useState<string[]>([
    "link.created",
    "link.updated",
    "link.deleted",
  ]);
  const [newSecret, setNewSecret] = useState<string | null>(null);
  const [error, setError] = useState("");

  const load = useCallback(async () => {
    const [k, w] = await Promise.all([klyroApi.listApiKeys(), klyroApi.listWebhooks()]);
    setKeys(k.items);
    setWebhooks(w.items);
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  async function createKey(e: React.FormEvent) {
    e.preventDefault();
    if (!keyName.trim()) return;
    setError("");
    try {
      const created = await klyroApi.createApiKey({ name: keyName.trim() });
      setNewToken(created.token);
      setKeyName("");
      await load();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to create API key");
    }
  }

  async function createHook(e: React.FormEvent) {
    e.preventDefault();
    if (!hookName.trim() || !hookUrl.trim()) return;
    setError("");
    try {
      const created = await klyroApi.createWebhook({
        name: hookName.trim(),
        url: hookUrl.trim(),
        events: hookEvents,
      });
      setNewSecret(created.secret ?? null);
      setHookName("");
      setHookUrl("");
      await load();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to create webhook");
    }
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-xl font-semibold tracking-tight">Settings</h1>
        <p className="mt-0.5 text-xs text-[var(--ink-muted)]">
          Manage programmatic Bearer API keys and HMAC-SHA256 webhooks
        </p>
      </div>

      {error && (
        <div className="rounded-lg bg-[var(--negative-soft)] px-4 py-2.5 text-xs text-[var(--negative)]">
          {error}
        </div>
      )}

      <section className="klyro-card space-y-4 p-5">
        <div className="flex items-center gap-2">
          <KeyRound size={15} strokeWidth={1.75} className="text-[var(--ink-muted)]" />
          <h2 className="text-sm font-medium">API Keys</h2>
        </div>

        <form onSubmit={createKey} className="flex gap-2">
          <input
            type="text"
            value={keyName}
            onChange={(e) => setKeyName(e.target.value)}
            placeholder="Key label (e.g. CI Deploy Bot)"
            className="klyro-input h-9 flex-1 px-3 text-xs"
          />
          <button
            type="submit"
            className="klyro-btn-primary inline-flex h-9 items-center gap-1.5 px-3.5 text-xs"
          >
            <Plus size={14} strokeWidth={2} />
            Create Key
          </button>
        </form>

        {newToken && (
          <div className="rounded-xl border border-[var(--positive)]/30 bg-[var(--positive-soft)] p-3.5 text-xs">
            <div className="font-medium text-[var(--positive)]">
              Copy this API key now — it will not be shown again
            </div>
            <div className="mt-2 flex items-center justify-between gap-2 rounded-lg bg-[var(--bg-card)] px-3 py-2 font-mono text-xs">
              <span className="truncate">{newToken}</span>
              <button
                type="button"
                onClick={() => {
                  navigator.clipboard.writeText(newToken).catch(() => {});
                  setCopiedToken(true);
                  setTimeout(() => setCopiedToken(false), 1500);
                }}
                className="inline-flex shrink-0 items-center gap-1 text-[var(--accent)]"
              >
                {copiedToken ? <Check size={13} /> : <Copy size={13} />}
                {copiedToken ? "Copied" : "Copy"}
              </button>
            </div>
          </div>
        )}

        <div className="divide-y divide-[var(--border-subtle)]">
          {keys.length === 0 ? (
            <p className="py-5 text-center text-xs text-[var(--ink-muted)]">No API keys created</p>
          ) : (
            keys.map((k) => (
              <div key={k.id} className="flex flex-wrap items-center justify-between gap-2 py-3 text-xs">
                <div>
                  <div className="flex items-center gap-2">
                    <span className="font-medium">{k.name}</span>
                    <span className="font-mono text-[11px] text-[var(--ink-muted)]">
                      {k.key_prefix}…
                    </span>
                    {k.revoked_at && (
                      <span className="rounded bg-[var(--negative-soft)] px-1.5 py-0.5 text-[10px] text-[var(--negative)]">
                        Revoked
                      </span>
                    )}
                  </div>
                  <div className="mt-0.5 text-[11px] text-[var(--ink-muted)]">
                    Created {new Date(k.created_at).toLocaleDateString()} ·{" "}
                    {k.last_used_at
                      ? `Last used ${new Date(k.last_used_at).toLocaleString()}`
                      : "Never used"}
                  </div>
                </div>
                <div className="flex items-center gap-2">
                  {!k.revoked_at && (
                    <button
                      type="button"
                      onClick={() => klyroApi.revokeApiKey(k.id).then(load)}
                      className="klyro-btn-secondary h-8 px-2.5 text-xs"
                    >
                      Revoke
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => klyroApi.deleteApiKey(k.id).then(load)}
                    className="flex h-8 w-8 items-center justify-center rounded-lg border border-[var(--border-subtle)] text-[var(--ink-muted)] hover:bg-[var(--negative-soft)] hover:text-[var(--negative)]"
                  >
                    <Trash2 size={13} strokeWidth={1.75} />
                  </button>
                </div>
              </div>
            ))
          )}
        </div>
      </section>

      <section className="klyro-card space-y-4 p-5">
        <div className="flex items-center gap-2">
          <Webhook size={15} strokeWidth={1.75} className="text-[var(--ink-muted)]" />
          <h2 className="text-sm font-medium">Webhooks</h2>
        </div>

        <form onSubmit={createHook} className="space-y-3">
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
            <input
              type="text"
              value={hookName}
              onChange={(e) => setHookName(e.target.value)}
              placeholder="Webhook name"
              className="klyro-input h-9 px-3 text-xs"
            />
            <input
              type="url"
              value={hookUrl}
              onChange={(e) => setHookUrl(e.target.value)}
              placeholder="https://hooks.example.com/klyro"
              className="klyro-input h-9 px-3 text-xs"
            />
          </div>
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap gap-3">
              {WEBHOOK_EVENTS.map((ev) => (
                <label
                  key={ev}
                  className="flex cursor-pointer items-center gap-1.5 font-mono text-xs text-[var(--ink-secondary)]"
                >
                  <input
                    type="checkbox"
                    checked={hookEvents.includes(ev)}
                    onChange={() =>
                      setHookEvents((prev) =>
                        prev.includes(ev) ? prev.filter((x) => x !== ev) : [...prev, ev],
                      )
                    }
                    className="h-4 w-4 accent-[var(--accent)]"
                  />
                  {ev}
                </label>
              ))}
            </div>
            <button
              type="submit"
              className="klyro-btn-primary inline-flex h-9 items-center gap-1.5 px-3.5 text-xs"
            >
              <Plus size={14} strokeWidth={2} />
              Add Webhook
            </button>
          </div>
        </form>

        {newSecret && (
          <div className="rounded-xl border border-[var(--positive)]/30 bg-[var(--positive-soft)] p-3 text-xs">
            Signing secret (save for HMAC verification):{" "}
            <code className="font-mono font-semibold">{newSecret}</code>
          </div>
        )}

        <div className="divide-y divide-[var(--border-subtle)]">
          {webhooks.length === 0 ? (
            <p className="py-5 text-center text-xs text-[var(--ink-muted)]">No webhooks configured</p>
          ) : (
            webhooks.map((w) => (
              <div key={w.id} className="flex flex-wrap items-center justify-between gap-2 py-3 text-xs">
                <div>
                  <div className="font-medium">{w.name}</div>
                  <div className="mt-0.5 font-mono text-[11px] text-[var(--ink-muted)]">{w.url}</div>
                  <div className="mt-1 flex flex-wrap items-center gap-2 text-[11px] text-[var(--ink-muted)]">
                    <span>{w.events.join(", ")}</span>
                    {w.last_status && (
                      <span className="rounded bg-[var(--bg-muted)] px-1.5 py-0.5 font-mono">
                        Last HTTP {w.last_status}
                      </span>
                    )}
                    {w.last_error && (
                      <span className="text-[var(--negative)]">{w.last_error}</span>
                    )}
                  </div>
                </div>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => klyroApi.testWebhook(w.id).then(load)}
                    className="klyro-btn-secondary inline-flex h-8 items-center gap-1.5 px-2.5 text-xs"
                  >
                    <Send size={12} strokeWidth={1.75} />
                    Test
                  </button>
                  <button
                    type="button"
                    onClick={() => klyroApi.deleteWebhook(w.id).then(load)}
                    className="flex h-8 w-8 items-center justify-center rounded-lg border border-[var(--border-subtle)] text-[var(--ink-muted)] hover:bg-[var(--negative-soft)] hover:text-[var(--negative)]"
                  >
                    <Trash2 size={13} strokeWidth={1.75} />
                  </button>
                </div>
              </div>
            ))
          )}
        </div>
      </section>
    </div>
  );
}
