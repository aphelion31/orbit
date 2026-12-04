import { useEffect, useState } from "react";
import { useParams } from "react-router";
import { WebsiteHeader, useWebsiteContext } from "~/components/WebsiteHeader";
import { apiFetch } from "~/lib/api";
import { formatCompact } from "~/lib/format";

export default function WebsiteJourneysRoute() {
  const { websiteId } = useParams();
  const { website, activeVisitors, preset, setPreset, range } = useWebsiteContext(websiteId);
  const [steps, setSteps] = useState(4);
  const [rows, setRows] = useState<{ items: string[]; count: number }[]>([]);

  useEffect(() => {
    if (!websiteId) return;
    void apiFetch<{ items: string[]; count: number }[]>(`/api/websites/${websiteId}/journeys`, {
      query: { ...range, steps },
    })
      .then((res) => setRows(Array.isArray(res) ? res : []))
      .catch(() => setRows([]));
  }, [websiteId, steps, range.startAt, range.endAt]);

  if (!websiteId) return null;

  return (
    <div className="space-y-4">
      <WebsiteHeader
        websiteId={websiteId}
        website={website}
        activeVisitors={activeVisitors}
        preset={preset}
        onPresetChange={setPreset}
        subtitle="User Journeys"
      />

      <div className="venus-card flex items-center gap-3 p-4 text-xs">
        <span className="font-semibold text-[var(--ink-secondary)]">Path depth:</span>
        {[3, 4, 5].map((s) => (
          <button
            key={s}
            type="button"
            onClick={() => setSteps(s)}
            className={`rounded-md px-3 py-1 font-medium ${
              steps === s ? "bg-[var(--accent)] text-[#14120F]" : "bg-[var(--bg-muted)]"
            }`}
          >
            {s} steps
          </button>
        ))}
      </div>

      <div className="venus-card divide-y divide-[var(--border-subtle)]">
        {rows.slice(0, 20).map((r, i) => (
          <div key={i} className="flex flex-wrap items-center justify-between gap-2 px-5 py-3 text-xs">
            <div className="flex flex-wrap items-center gap-1.5 font-mono">
              {r.items.map((step, j) => (
                <span key={j} className="flex items-center gap-1.5">
                  <span className="rounded bg-[var(--bg-muted)] px-2 py-1">{step}</span>
                  {j < r.items.length - 1 && <span className="text-[var(--accent)]">→</span>}
                </span>
              ))}
            </div>
            <span className="rounded-full bg-[var(--accent-soft)] px-2.5 py-0.5 tabular-nums font-bold">
              {formatCompact(r.count)} sessions
            </span>
          </div>
        ))}
      </div>
    </div>
  );
}
