import { useCallback, useEffect, useState, type FormEvent } from "react";
import { Copy, ExternalLink, Plus, Trash2 } from "lucide-react";
import { apiFetch } from "~/lib/api";
import { formatDateTime } from "~/lib/format";

interface LinkRow {
  id: string;
  name: string;
  url: string;
  slug: string;
  createdAt?: string;
}

export default function LinksRoute() {
  const [links, setLinks] = useState<LinkRow[]>([]);
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");

  const load = useCallback(async () => {
    const res = await apiFetch<{ data: LinkRow[] }>("/api/links", { query: { pageSize: 50 } }).catch(() => ({ data: [] }));
    setLinks(res.data ?? []);
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  async function onCreate(e: FormEvent) {
    e.preventDefault();
    await apiFetch("/api/links", { method: "POST", body: { name, url } });
    setName("");
    setUrl("");
    await load();
  }

  async function onDelete(id: string) {
    await apiFetch(`/api/links/${id}`, { method: "DELETE" });
    await load();
  }

  const origin = typeof window !== "undefined" ? window.location.origin : "";

  return (
    <div className="space-y-5">
      <div>
        <h1 className="text-2xl font-bold tracking-tight">Short Links</h1>
        <p className="text-xs text-[var(--ink-muted)]">Trackable `/apps/venus/q/:slug` redirect URLs</p>
      </div>

      <form onSubmit={onCreate} className="venus-card grid gap-3 p-4 sm:grid-cols-3">
        <input required value={name} onChange={(e) => setName(e.target.value)} placeholder="Campaign name" className="venus-input px-3 py-2 text-xs" />
        <input required type="url" value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://example.com/landing" className="venus-input px-3 py-2 text-xs" />
        <button type="submit" className="venus-btn-primary inline-flex items-center justify-center gap-1.5 rounded-lg px-3 py-2 text-xs">
          <Plus className="h-3.5 w-3.5" />
          Create Short Link
        </button>
      </form>

      <div className="venus-card overflow-hidden">
        <table className="w-full text-left text-xs">
          <thead>
            <tr className="border-b border-[var(--border-subtle)] bg-[var(--bg-muted)]/60 text-[var(--ink-secondary)]">
              <th className="px-4 py-3">Name</th>
              <th className="px-4 py-3">Short URL</th>
              <th className="px-4 py-3">Destination</th>
              <th className="px-4 py-3 text-right">Created</th>
              <th className="px-4 py-3 text-right">Actions</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-[var(--border-subtle)]">
            {links.map((l) => (
              <tr key={l.id} className="hover:bg-[var(--bg-muted)]/40">
                <td className="px-4 py-3 font-semibold">{l.name}</td>
                <td className="px-4 py-3 font-mono text-[var(--accent)]">
                  /apps/venus/q/{l.slug}
                  <button
                    type="button"
                    onClick={() => void navigator.clipboard?.writeText(`${origin}/apps/venus/q/${l.slug}`)}
                    className="ml-2 text-[var(--ink-muted)] hover:text-[var(--ink-primary)]"
                    title="Copy URL"
                  >
                    <Copy className="inline h-3 w-3" />
                  </button>
                </td>
                <td className="px-4 py-3 truncate max-w-xs text-[var(--ink-secondary)]">
                  <a href={l.url} target="_blank" rel="noreferrer" className="inline-flex items-center gap-1 hover:underline">
                    {l.url}
                    <ExternalLink className="h-3 w-3" />
                  </a>
                </td>
                <td className="px-4 py-3 text-right text-[var(--ink-muted)]">{formatDateTime(l.createdAt)}</td>
                <td className="px-4 py-3 text-right">
                  <button type="button" onClick={() => void onDelete(l.id)} className="text-[var(--ink-muted)] hover:text-[var(--negative)]">
                    <Trash2 className="h-4 w-4" />
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
