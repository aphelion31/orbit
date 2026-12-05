import { useEffect, useState } from "react";
import { useParams } from "react-router";
import { WebsiteHeader, useWebsiteContext } from "~/components/WebsiteHeader";
import { apiFetch } from "~/lib/api";
import { countryLabel, formatCompact, formatDuration, formatPercent } from "~/lib/format";

const DIMS = ["path", "referrer", "browser", "os", "device", "country", "channel"];

export default function WebsiteBreakdownRoute() {
  const { websiteId } = useParams();
  const { website, activeVisitors, preset, setPreset, range } = useWebsiteContext(websiteId);
  const [selected, setSelected] = useState<string[]>(["path", "browser", "country"]);
  const [rows, setRows] = useState<Record<string, unknown>[]>([]);

  useEffect(() => {
    if (!websiteId || selected.length === 0) return;
    void apiFetch<Record<string, unknown>[]>(`/api/websites/${websiteId}/breakdown`, {
      query: { ...range, fields: selected.join(",") },
    })
      .then((res) => setRows(Array.isArray(res) ? res : []))
      .catch(() => setRows([]));
  }, [websiteId, selected, range.startAt, range.endAt]);

  function toggle(dim: string) {
    setSelected((prev) =>
      prev.includes(dim) ? (prev.length > 1 ? prev.filter((x) => x !== dim) : prev) : [...prev, dim],
    );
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
        subtitle="Breakdown"
      />

      <div className="venus-card flex flex-wrap items-center gap-2 p-4">
        <span className="mr-2 text-xs font-semibold text-[var(--ink-secondary)]">Dimensions:</span>
        {DIMS.map((d) => (
          <button
            key={d}
            type="button"
            onClick={() => toggle(d)}
            className={`rounded-full px-3 py-1 text-xs font-medium ${
              selected.includes(d)
                ? "bg-[var(--accent)] text-[#14120F]"
                : "border border-[var(--border-subtle)] bg-[var(--bg-muted)] text-[var(--ink-secondary)]"
            }`}
          >
            {d}
          </button>
        ))}
      </div>

      <div className="venus-card overflow-x-auto">
        <table className="w-full text-left text-xs">
          <thead>
            <tr className="border-b border-[var(--border-subtle)] bg-[var(--bg-muted)]/60 text-[var(--ink-secondary)]">
              {selected.map((d) => (
                <th key={d} className="px-4 py-3 capitalize">{d}</th>
              ))}
              <th className="px-4 py-3 text-right">Visitors</th>
              <th className="px-4 py-3 text-right">Visits</th>
              <th className="px-4 py-3 text-right">Views</th>
              <th className="px-4 py-3 text-right">Bounce rate</th>
              <th className="px-4 py-3 text-right">Avg duration</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-[var(--border-subtle)]">
            {rows.slice(0, 40).map((r, idx) => {
              const visits = Number(r.visits ?? 0);
              const bounces = Number(r.bounces ?? 0);
              const totaltime = Number(r.totaltime ?? 0);
              return (
                <tr key={idx} className="hover:bg-[var(--bg-muted)]/40">
                  {selected.map((d) => (
                    <td key={d} className="px-4 py-2 font-medium">
                      {d === "country" && r[d] ? countryLabel(String(r[d])) : String(r[d] ?? "—")}
                    </td>
                  ))}
                  <td className="px-4 py-2 text-right tabular-nums font-semibold">{formatCompact(Number(r.visitors ?? 0))}</td>
                  <td className="px-4 py-2 text-right tabular-nums">{formatCompact(visits)}</td>
                  <td className="px-4 py-2 text-right tabular-nums">{formatCompact(Number(r.views ?? 0))}</td>
                  <td className="px-4 py-2 text-right tabular-nums">
                    {formatPercent(visits > 0 ? (Math.min(visits, bounces) / visits) * 100 : 0)}
                  </td>
                  <td className="px-4 py-2 text-right tabular-nums">
                    {formatDuration(visits > 0 ? totaltime / visits : 0)}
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
