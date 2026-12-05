import { useCallback, useEffect, useState, type FormEvent } from "react";
import { Copy, Plus, Trash2 } from "lucide-react";
import { apiFetch } from "~/lib/api";
import { formatDateTime } from "~/lib/format";

interface PixelRow {
  id: string;
  name: string;
  slug: string;
  createdAt?: string;
}

export default function PixelsRoute() {
  const [pixels, setPixels] = useState<PixelRow[]>([]);
  const [name, setName] = useState("");

  const load = useCallback(async () => {
    const res = await apiFetch<{ data: PixelRow[] }>("/api/pixels", { query: { pageSize: 50 } }).catch(() => ({ data: [] }));
    setPixels(res.data ?? []);
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  async function onCreate(e: FormEvent) {
    e.preventDefault();
    await apiFetch("/api/pixels", { method: "POST", body: { name } });
    setName("");
    await load();
  }

  async function onDelete(id: string) {
    await apiFetch(`/api/pixels/${id}`, { method: "DELETE" });
    await load();
  }

  const origin = typeof window !== "undefined" ? window.location.origin : "";

  return (
    <div className="space-y-5">
      <div>
        <h1 className="text-2xl font-bold tracking-tight">Tracking Pixels</h1>
        <p className="text-xs text-[var(--ink-muted)]">1×1 GIF `/apps/venus/p/:slug` pixels for emails and external embeds</p>
      </div>

      <form onSubmit={onCreate} className="venus-card flex gap-3 p-4">
        <input required value={name} onChange={(e) => setName(e.target.value)} placeholder="Pixel name (e.g. Weekly Newsletter)" className="venus-input flex-1 px-3 py-2 text-xs" />
        <button type="submit" className="venus-btn-primary inline-flex items-center gap-1.5 rounded-lg px-4 py-2 text-xs">
          <Plus className="h-3.5 w-3.5" />
          Create Pixel
        </button>
      </form>

      <div className="venus-card overflow-hidden">
        <table className="w-full text-left text-xs">
          <thead>
            <tr className="border-b border-[var(--border-subtle)] bg-[var(--bg-muted)]/60 text-[var(--ink-secondary)]">
              <th className="px-4 py-3">Name</th>
              <th className="px-4 py-3">Embed Tag</th>
              <th className="px-4 py-3 text-right">Created</th>
              <th className="px-4 py-3 text-right">Actions</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-[var(--border-subtle)]">
            {pixels.map((p) => {
              const tag = `<img src="${origin}/apps/venus/p/${p.slug}" alt="" width="1" height="1" />`;
              return (
                <tr key={p.id} className="hover:bg-[var(--bg-muted)]/40">
                  <td className="px-4 py-3 font-semibold">{p.name}</td>
                  <td className="px-4 py-3 font-mono text-[var(--accent)]">
                    /apps/venus/p/{p.slug}
                    <button
                      type="button"
                      onClick={() => void navigator.clipboard?.writeText(tag)}
                      className="ml-2 text-[var(--ink-muted)] hover:text-[var(--ink-primary)]"
                      title="Copy HTML img tag"
                    >
                      <Copy className="inline h-3 w-3" />
                    </button>
                  </td>
                  <td className="px-4 py-3 text-right text-[var(--ink-muted)]">{formatDateTime(p.createdAt)}</td>
                  <td className="px-4 py-3 text-right">
                    <button type="button" onClick={() => void onDelete(p.id)} className="text-[var(--ink-muted)] hover:text-[var(--negative)]">
                      <Trash2 className="h-4 w-4" />
                    </button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </div>
  );
}
