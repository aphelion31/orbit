import { useEffect, useState } from "react";
import { useParams } from "react-router";
import { WebsiteHeader, useWebsiteContext } from "~/components/WebsiteHeader";
import { apiFetch } from "~/lib/api";

interface RetentionCell {
  date: string;
  day: number;
  visitors: number;
  returnVisitors: number;
  percentage: number;
}

export default function WebsiteRetentionRoute() {
  const { websiteId } = useParams();
  const { website, activeVisitors, preset, setPreset, range } = useWebsiteContext(websiteId);
  const [rows, setRows] = useState<RetentionCell[]>([]);

  useEffect(() => {
    if (!websiteId) return;
    void apiFetch<RetentionCell[]>(`/api/websites/${websiteId}/retention`, { query: range })
      .then((res) => setRows(Array.isArray(res) ? res : []))
      .catch(() => setRows([]));
  }, [websiteId, range.startAt, range.endAt]);

  if (!websiteId) return null;

  const byDate = new Map<string, { visitors: number; days: Map<number, number> }>();
  for (const r of rows) {
    const key = r.date.slice(0, 10);
    if (!byDate.has(key)) byDate.set(key, { visitors: r.visitors, days: new Map() });
    byDate.get(key)!.days.set(r.day, r.percentage);
  }
  const cohorts = Array.from(byDate.entries()).slice(-10);
  const maxDays = [0, 1, 2, 3, 4, 5, 6, 7];

  return (
    <div className="space-y-4">
      <WebsiteHeader
        websiteId={websiteId}
        website={website}
        activeVisitors={activeVisitors}
        preset={preset}
        onPresetChange={setPreset}
        subtitle="Retention"
      />

      <div className="venus-card overflow-x-auto p-4">
        <table className="w-full text-center text-xs">
          <thead>
            <tr className="border-b border-[var(--border-subtle)] text-[var(--ink-secondary)]">
              <th className="px-3 py-2 text-left">Cohort</th>
              <th className="px-3 py-2 text-right">Visitors</th>
              {maxDays.map((d) => (
                <th key={d} className="px-2 py-2">Day {d}</th>
              ))}
            </tr>
          </thead>
          <tbody className="divide-y divide-[var(--border-subtle)]">
            {cohorts.map(([date, info]) => (
              <tr key={date}>
                <td className="px-3 py-2 text-left font-mono">{date}</td>
                <td className="px-3 py-2 text-right tabular-nums font-semibold">{info.visitors}</td>
                {maxDays.map((d) => {
                  const pct = info.days.get(d);
                  const alpha = pct ? Math.max(0.12, Math.min(0.95, pct / 100)) : 0;
                  return (
                    <td key={d} className="p-1">
                      <div
                        className="rounded px-2 py-1.5 tabular-nums font-medium"
                        style={
                          pct !== undefined
                            ? { backgroundColor: `rgba(200, 146, 40, ${alpha})` }
                            : { backgroundColor: "var(--bg-muted)" }
                        }
                      >
                        {pct !== undefined ? `${Math.round(pct)}%` : "—"}
                      </div>
                    </td>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
