import { useCallback, useEffect, useState } from "react";
import { CheckCircle2, Globe, Plus, RefreshCw, Trash2 } from "lucide-react";
import { klyroApi } from "~/lib/api";
import type { KlyroDomain } from "~/lib/types";

export default function DomainsPage() {
  const [domains, setDomains] = useState<KlyroDomain[]>([]);
  const [slug, setSlug] = useState("");
  const [placeholderUrl, setPlaceholderUrl] = useState("");
  const [notFoundUrl, setNotFoundUrl] = useState("");
  const [caseSensitive, setCaseSensitive] = useState(false);
  const [verifyingId, setVerifyingId] = useState<string | null>(null);
  const [error, setError] = useState("");

  const load = useCallback(async () => {
    const res = await klyroApi.listDomains();
    setDomains(res.items);
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  async function addDomain(e: React.FormEvent) {
    e.preventDefault();
    setError("");
    try {
      await klyroApi.createDomain({
        slug,
        placeholder_url: placeholderUrl.trim() || null,
        not_found_url: notFoundUrl.trim() || null,
        case_sensitive: caseSensitive,
      });
      setSlug("");
      setPlaceholderUrl("");
      setNotFoundUrl("");
      setCaseSensitive(false);
      await load();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to add domain");
    }
  }

  async function verify(id: string) {
    setVerifyingId(id);
    try {
      await klyroApi.verifyDomain(id);
      await load();
    } finally {
      setVerifyingId(null);
    }
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-xl font-semibold tracking-tight">Domains</h1>
        <p className="mt-0.5 text-xs text-[var(--ink-muted)]">
          Manage short link domains, root fallback redirects, and case sensitivity
        </p>
      </div>

      <form onSubmit={addDomain} className="klyro-card space-y-4 p-5">
        <h2 className="text-sm font-medium">Add custom domain</h2>
        {error && (
          <div className="rounded-lg bg-[var(--negative-soft)] px-3 py-2 text-xs text-[var(--negative)]">
            {error}
          </div>
        )}
        <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
          <input
            type="text"
            required
            value={slug}
            onChange={(e) => setSlug(e.target.value)}
            placeholder="go.yourdomain.com"
            className="klyro-input h-9 px-3 font-mono text-xs"
          />
          <input
            type="text"
            value={placeholderUrl}
            onChange={(e) => setPlaceholderUrl(e.target.value)}
            placeholder="Root redirect URL (optional)"
            className="klyro-input h-9 px-3 text-xs"
          />
          <input
            type="text"
            value={notFoundUrl}
            onChange={(e) => setNotFoundUrl(e.target.value)}
            placeholder="404 redirect URL (optional)"
            className="klyro-input h-9 px-3 text-xs"
          />
        </div>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <label className="flex cursor-pointer items-center gap-2 text-xs text-[var(--ink-secondary)]">
            <input
              type="checkbox"
              checked={caseSensitive}
              onChange={(e) => setCaseSensitive(e.target.checked)}
              className="h-4 w-4 accent-[var(--accent)]"
            />
            Case-sensitive slugs
          </label>
          <button
            type="submit"
            className="klyro-btn-primary inline-flex h-9 items-center gap-1.5 px-3.5 text-xs"
          >
            <Plus size={14} strokeWidth={2} />
            Add Domain
          </button>
        </div>
      </form>

      <div className="klyro-card divide-y divide-[var(--border-subtle)] overflow-hidden">
        {domains.map((d) => (
          <div
            key={d.id}
            className="flex flex-wrap items-center justify-between gap-3 px-5 py-4"
          >
            <div>
              <div className="flex items-center gap-2">
                <Globe size={15} strokeWidth={1.75} className="text-[var(--ink-muted)]" />
                <span className="font-mono text-sm font-semibold">{d.slug}</span>
                {d.is_primary && (
                  <span className="rounded bg-[var(--accent-soft)] px-2 py-0.5 text-[10px] font-medium text-[var(--accent)]">
                    Primary
                  </span>
                )}
                <span
                  className={`inline-flex items-center gap-1 rounded px-2 py-0.5 text-[10px] font-medium ${
                    d.verified
                      ? "bg-[var(--positive-soft)] text-[var(--positive)]"
                      : "bg-[var(--warning-soft)] text-[var(--warning)]"
                  }`}
                >
                  <CheckCircle2 size={11} strokeWidth={1.75} />
                  {d.verified ? "Verified" : "Unverified"}
                </span>
              </div>
              <div className="mt-1 flex flex-wrap gap-3 text-xs text-[var(--ink-muted)]">
                <span className="tabular-nums">{d.link_count ?? 0} links</span>
                {d.placeholder_url && <span>Root → {d.placeholder_url}</span>}
                {d.not_found_url && <span>404 → {d.not_found_url}</span>}
              </div>
            </div>

            <div className="flex items-center gap-2">
              {!d.is_primary && (
                <button
                  type="button"
                  onClick={() => klyroApi.updateDomain(d.id, { is_primary: true }).then(load)}
                  className="klyro-btn-secondary h-8 px-2.5 text-xs"
                >
                  Set primary
                </button>
              )}
              <button
                type="button"
                onClick={() => verify(d.id)}
                disabled={verifyingId === d.id}
                className="klyro-btn-secondary inline-flex h-8 items-center gap-1.5 px-2.5 text-xs"
              >
                <RefreshCw
                  size={12}
                  strokeWidth={1.75}
                  className={verifyingId === d.id ? "animate-spin" : ""}
                />
                Verify DNS
              </button>
              {!d.is_primary && (
                <button
                  type="button"
                  onClick={() => klyroApi.deleteDomain(d.id).then(load)}
                  className="flex h-8 w-8 items-center justify-center rounded-lg border border-[var(--border-subtle)] text-[var(--ink-muted)] hover:bg-[var(--negative-soft)] hover:text-[var(--negative)]"
                >
                  <Trash2 size={14} strokeWidth={1.75} />
                </button>
              )}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
