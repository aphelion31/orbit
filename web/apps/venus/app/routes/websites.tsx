import { useCallback, useEffect, useState, type FormEvent } from "react";
import { Link } from "react-router";
import { ExternalLink, Plus, Search, Settings, Trash2, X } from "lucide-react";
import { WebsiteFavicon } from "~/components/WebsiteFavicon";
import { apiFetch } from "~/lib/api";
import { formatDateTime } from "~/lib/format";

interface WebsiteRow {
  id: string;
  name: string;
  domain?: string;
  shareId?: string;
  createdAt?: string;
}

export default function WebsitesRoute() {
  const [websites, setWebsites] = useState<WebsiteRow[]>([]);
  const [search, setSearch] = useState("");
  const [loading, setLoading] = useState(true);
  const [openModal, setOpenModal] = useState(false);
  const [name, setName] = useState("");
  const [domain, setDomain] = useState("");
  const [shareId, setShareId] = useState("");
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const res = await apiFetch<{ data: WebsiteRow[] }>("/api/websites", {
        query: { search: search || undefined, pageSize: 100 },
      });
      setWebsites(res.data ?? []);
    } finally {
      setLoading(false);
    }
  }, [search]);

  useEffect(() => {
    void load();
  }, [load]);

  async function onCreate(e: FormEvent) {
    e.preventDefault();
    setError(null);
    try {
      await apiFetch("/api/websites", {
        method: "POST",
        body: {
          name,
          domain,
          shareId: shareId.trim() || undefined,
        },
      });
      setName("");
      setDomain("");
      setShareId("");
      setOpenModal(false);
      await load();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to create website");
    }
  }

  async function onDelete(id: string, siteName: string) {
    if (!window.confirm(`Delete website "${siteName}"?`)) return;
    await apiFetch(`/api/websites/${id}`, { method: "DELETE" });
    await load();
  }

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-2xl font-bold tracking-tight">Websites</h1>
          <p className="text-xs text-[var(--ink-muted)]">Manage tracked domains and embed scripts</p>
        </div>
        <button
          type="button"
          onClick={() => setOpenModal(true)}
          className="venus-btn-primary inline-flex items-center gap-1.5 rounded-lg px-3.5 py-2 text-xs"
        >
          <Plus className="h-4 w-4" />
          Add website
        </button>
      </div>

      <div className="relative max-w-xs">
        <Search className="pointer-events-none absolute top-2.5 left-3 h-4 w-4 text-[var(--ink-muted)]" />
        <input
          value={search}
          onChange={(e) => setSearch(e.target.value)}
          placeholder="Search websites..."
          className="venus-input w-full py-2 pr-3 pl-9 text-sm"
        />
      </div>

      <div className="venus-card overflow-hidden">
        <table className="w-full text-left text-sm">
          <thead>
            <tr className="border-b border-[var(--border-subtle)] bg-[var(--bg-muted)]/60 text-xs font-semibold text-[var(--ink-secondary)]">
              <th className="px-4 py-3">Name</th>
              <th className="px-4 py-3">Domain</th>
              <th className="px-4 py-3">Share</th>
              <th className="px-4 py-3">Created</th>
              <th className="px-4 py-3 text-right">Actions</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-[var(--border-subtle)]">
            {loading ? (
              <tr>
                <td colSpan={5} className="px-4 py-8 text-center text-xs text-[var(--ink-muted)]">
                  Loading...
                </td>
              </tr>
            ) : websites.length === 0 ? (
              <tr>
                <td colSpan={5} className="px-4 py-8 text-center text-xs text-[var(--ink-muted)]">
                  No websites found.
                </td>
              </tr>
            ) : (
              websites.map((w) => (
                <tr key={w.id} className="hover:bg-[var(--bg-muted)]/40">
                  <td className="px-4 py-3 font-medium">
                    <Link
                      to={`/websites/${w.id}`}
                      className="inline-flex items-center gap-2 hover:text-[var(--accent)]"
                    >
                      <WebsiteFavicon websiteId={w.id} domain={w.domain} size="sm" bare />
                      {w.name}
                    </Link>
                  </td>
                  <td className="px-4 py-3 text-xs text-[var(--ink-secondary)]">{w.domain || "—"}</td>
                  <td className="px-4 py-3 text-xs">
                    {w.shareId ? (
                      <Link
                        to={`/share/${w.shareId}`}
                        className="inline-flex items-center gap-1 rounded bg-[var(--accent-soft)] px-2 py-0.5 font-medium text-[var(--accent-active)] dark:text-[var(--accent-light)]"
                      >
                        /apps/venus/share/{w.shareId}
                        <ExternalLink className="h-3 w-3" />
                      </Link>
                    ) : (
                      <span className="text-[var(--ink-muted)]">Private</span>
                    )}
                  </td>
                  <td className="px-4 py-3 text-xs text-[var(--ink-muted)]">{formatDateTime(w.createdAt)}</td>
                  <td className="px-4 py-3 text-right">
                    <div className="inline-flex items-center gap-1">
                      <Link
                        to={`/websites/${w.id}`}
                        className="rounded-md border border-[var(--border-subtle)] px-2.5 py-1 text-xs font-medium hover:border-[var(--accent)]"
                      >
                        View
                      </Link>
                      <Link
                        to={`/websites/${w.id}/settings`}
                        className="rounded-md p-1.5 text-[var(--ink-muted)] hover:bg-[var(--bg-muted)] hover:text-[var(--ink-primary)]"
                        title="Settings"
                      >
                        <Settings className="h-4 w-4" />
                      </Link>
                      <button
                        type="button"
                        onClick={() => void onDelete(w.id, w.name)}
                        className="rounded-md p-1.5 text-[var(--ink-muted)] hover:bg-[var(--negative-soft)] hover:text-[var(--negative)]"
                        title="Delete"
                      >
                        <Trash2 className="h-4 w-4" />
                      </button>
                    </div>
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </div>

      {openModal && (
        <div className="fixed inset-0 z-50 grid place-items-center bg-black/50 p-4">
          <div className="venus-card w-full max-w-md p-6 shadow-xl">
            <div className="flex items-center justify-between">
              <h2 className="text-base font-semibold">Add website</h2>
              <button type="button" onClick={() => setOpenModal(false)} className="rounded p-1 hover:bg-[var(--bg-muted)]">
                <X className="h-4 w-4" />
              </button>
            </div>
            {error && (
              <div className="mt-3 rounded bg-[var(--negative-soft)] px-3 py-2 text-xs text-[var(--negative)]">{error}</div>
            )}
            <form onSubmit={onCreate} className="mt-4 space-y-3">
              <div>
                <label className="mb-1 block text-xs font-semibold text-[var(--ink-secondary)]">Name</label>
                <input
                  required
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  placeholder="Venus Cloud"
                  className="venus-input w-full px-3 py-2 text-sm"
                />
              </div>
              <div>
                <label className="mb-1 block text-xs font-semibold text-[var(--ink-secondary)]">Domain</label>
                <input
                  required
                  value={domain}
                  onChange={(e) => setDomain(e.target.value)}
                  placeholder="venus.analytics"
                  className="venus-input w-full px-3 py-2 text-sm"
                />
              </div>
              <div>
                <label className="mb-1 block text-xs font-semibold text-[var(--ink-secondary)]">
                  Public Share Slug (optional)
                </label>
                <input
                  value={shareId}
                  onChange={(e) => setShareId(e.target.value)}
                  placeholder="venus-live"
                  className="venus-input w-full px-3 py-2 text-sm"
                />
              </div>
              <div className="flex justify-end gap-2 pt-2">
                <button
                  type="button"
                  onClick={() => setOpenModal(false)}
                  className="rounded-lg border border-[var(--border-subtle)] px-3.5 py-2 text-xs font-medium"
                >
                  Cancel
                </button>
                <button type="submit" className="venus-btn-primary rounded-lg px-4 py-2 text-xs">
                  Save
                </button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
}
