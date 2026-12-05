import { useCallback, useEffect, useState, type FormEvent } from "react";
import { useParams } from "react-router";
import { Plus, Trash2 } from "lucide-react";
import { WebsiteHeader, useWebsiteContext } from "~/components/WebsiteHeader";
import { apiFetch } from "~/lib/api";
import { formatDateTime } from "~/lib/format";

interface SegmentRow {
  id: string;
  name: string;
  type: string;
  parameters: Record<string, unknown>;
  createdAt?: string;
}

export default function WebsiteSegmentsRoute() {
  const { websiteId } = useParams();
  const { website, activeVisitors, preset, setPreset } = useWebsiteContext(websiteId);
  const [segments, setSegments] = useState<SegmentRow[]>([]);
  const [name, setName] = useState("");
  const [browser, setBrowser] = useState("eq.chrome");

  const load = useCallback(async () => {
    if (!websiteId) return;
    const res = await apiFetch<{ data: SegmentRow[] }>(`/api/websites/${websiteId}/segments`, {
      query: { pageSize: 50 },
    }).catch(() => ({ data: [] }));
    setSegments(res.data ?? []);
  }, [websiteId]);

  useEffect(() => {
    void load();
  }, [load]);

  async function onCreate(e: FormEvent) {
    e.preventDefault();
    if (!websiteId) return;
    await apiFetch(`/api/websites/${websiteId}/segments`, {
      method: "POST",
      body: { type: "segment", name, parameters: { browser } },
    });
    setName("");
    await load();
  }

  async function onDelete(id: string) {
    if (!websiteId) return;
    await apiFetch(`/api/websites/${websiteId}/segments/${id}`, { method: "DELETE" });
    await load();
  }

  if (!websiteId) return null;

  return (
    <div className="space-y-4">
      <WebsiteHeader
        websiteId={websiteId}
        website={website}
        activeVisitors={activeVisitors}
        preset={preset}
        onPresetChange={setPreset}
        subtitle="Segments"
      />

      <form onSubmit={onCreate} className="venus-card grid gap-3 p-4 sm:grid-cols-3">
        <input required value={name} onChange={(e) => setName(e.target.value)} placeholder="Segment name" className="venus-input px-3 py-2 text-xs" />
        <input required value={browser} onChange={(e) => setBrowser(e.target.value)} placeholder="Filter (e.g. eq.chrome)" className="venus-input px-3 py-2 text-xs" />
        <button type="submit" className="venus-btn-primary inline-flex items-center justify-center gap-1.5 rounded-lg px-3 py-2 text-xs">
          <Plus className="h-3.5 w-3.5" />
          Save Segment
        </button>
      </form>

      <div className="venus-card divide-y divide-[var(--border-subtle)]">
        {segments.length === 0 ? (
          <div className="p-8 text-center text-xs text-[var(--ink-muted)]">No saved segments yet.</div>
        ) : (
          segments.map((s) => (
            <div key={s.id} className="flex items-center justify-between px-5 py-3 text-xs">
              <div>
                <div className="font-semibold text-[var(--ink-primary)]">{s.name}</div>
                <div className="font-mono text-[var(--ink-muted)]">{JSON.stringify(s.parameters)}</div>
              </div>
              <div className="flex items-center gap-3">
                <span className="text-[var(--ink-muted)]">{formatDateTime(s.createdAt)}</span>
                <button type="button" onClick={() => void onDelete(s.id)} className="text-[var(--ink-muted)] hover:text-[var(--negative)]">
                  <Trash2 className="h-4 w-4" />
                </button>
              </div>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
