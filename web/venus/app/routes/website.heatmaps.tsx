import { useEffect, useState } from "react";
import { useParams } from "react-router";
import { WebsiteHeader, useWebsiteContext } from "~/components/WebsiteHeader";
import { apiFetch } from "~/lib/api";

interface HeatmapResponse {
  mode: string;
  pages: { urlPath: string; count: number; sessions: number }[];
  points: { x: number; y: number; pageX?: number; pageY?: number; count?: number }[];
  scroll?: { buckets: { depth: number; sessions: number }[]; totalSessions: number };
}

export default function WebsiteHeatmapsRoute() {
  const { websiteId } = useParams();
  const { website, activeVisitors, preset, setPreset, range } = useWebsiteContext(websiteId);
  const [mode, setMode] = useState<"click" | "scroll">("click");
  const [urlPath, setUrlPath] = useState("");
  const [data, setData] = useState<HeatmapResponse | null>(null);

  useEffect(() => {
    if (!websiteId) return;
    void apiFetch<HeatmapResponse>(`/api/websites/${websiteId}/heatmaps`, {
      query: { ...range, mode, urlPath: urlPath || undefined },
    })
      .then(setData)
      .catch(() => setData(null));
  }, [websiteId, mode, urlPath, range.startAt, range.endAt]);

  if (!websiteId) return null;

  const points = data?.points ?? [];
  const buckets = data?.scroll?.buckets ?? [];
  const maxSessions = Math.max(1, data?.scroll?.totalSessions ?? 1);

  return (
    <div className="space-y-4">
      <WebsiteHeader
        websiteId={websiteId}
        website={website}
        activeVisitors={activeVisitors}
        preset={preset}
        onPresetChange={setPreset}
        subtitle="Heatmaps"
      />

      <div className="venus-card flex flex-wrap items-center justify-between gap-3 p-4 text-xs">
        <div className="flex rounded-lg bg-[var(--bg-muted)] p-0.5">
          {(["click", "scroll"] as const).map((m) => (
            <button
              key={m}
              type="button"
              onClick={() => setMode(m)}
              className={`rounded-md px-3 py-1.5 font-medium capitalize ${
                mode === m ? "bg-[var(--bg-card)] text-[var(--ink-primary)]" : "text-[var(--ink-secondary)]"
              }`}
            >
              {m} map
            </button>
          ))}
        </div>
        <select
          value={urlPath}
          onChange={(e) => setUrlPath(e.target.value)}
          className="venus-input px-3 py-1.5 text-xs"
        >
          <option value="">All recorded paths</option>
          {(data?.pages ?? []).map((p) => (
            <option key={p.urlPath} value={p.urlPath}>
              {p.urlPath} ({p.count} events)
            </option>
          ))}
        </select>
      </div>

      {mode === "click" ? (
        <div className="venus-card p-5">
          <div className="mb-2 flex items-center justify-between text-xs text-[var(--ink-muted)]">
            <span>Normalized 1440×900 click coordinates</span>
            <span>{points.length} clustered points</span>
          </div>
          <div className="relative h-[420px] w-full overflow-hidden rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-muted)]/60">
            <svg viewBox="0 0 1440 900" className="h-full w-full">
              {points.map((pt, i) => {
                const cx = Number(pt.pageX ?? pt.x ?? 0);
                const cy = Number(pt.pageY ?? pt.y ?? 0);
                const r = Math.min(48, 14 + Number(pt.count ?? 1) * 4);
                return (
                  <g key={i}>
                    <circle cx={cx} cy={cy} r={r} fill="rgba(200, 146, 40, 0.25)" />
                    <circle cx={cx} cy={cy} r={Math.max(5, r * 0.4)} fill="#C89228" />
                  </g>
                );
              })}
            </svg>
          </div>
        </div>
      ) : (
        <div className="venus-card space-y-2 p-5">
          <h2 className="text-sm font-bold">Scroll Depth Distribution</h2>
          {buckets.map((b) => {
            const pct = Math.round((b.sessions / maxSessions) * 100);
            return (
              <div key={b.depth} className="flex items-center gap-3 text-xs">
                <span className="w-12 tabular-nums font-mono">{b.depth}%</span>
                <div className="h-5 flex-1 overflow-hidden rounded bg-[var(--bg-muted)]">
                  <div className="h-full bg-[var(--accent)]" style={{ width: `${Math.max(2, pct)}%` }} />
                </div>
                <span className="w-20 text-right tabular-nums">{b.sessions} visits</span>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
