import { useEffect, useState } from "react";
import { useParams } from "react-router";
import { WebsiteHeader, useWebsiteContext } from "~/components/WebsiteHeader";
import { apiFetch } from "~/lib/api";

type CwvMetric = "lcp" | "inp" | "cls" | "fcp" | "ttfb";

interface Percentiles {
  p50: number;
  p75: number;
  p95: number;
}

interface PerfStats {
  lcp: Percentiles;
  inp: Percentiles;
  cls: Percentiles;
  fcp: Percentiles;
  ttfb: Percentiles;
  count: number;
}

const THRESHOLDS: Record<CwvMetric, { label: string; unit: string; good: number; poor: number; digits?: number }> = {
  lcp: { label: "Largest Contentful Paint", unit: "ms", good: 2500, poor: 4000 },
  inp: { label: "Interaction to Next Paint", unit: "ms", good: 200, poor: 500 },
  cls: { label: "Cumulative Layout Shift", unit: "", good: 0.1, poor: 0.25, digits: 3 },
  fcp: { label: "First Contentful Paint", unit: "ms", good: 1800, poor: 3000 },
  ttfb: { label: "Time to First Byte", unit: "ms", good: 800, poor: 1800 },
};

function badgeFor(metric: CwvMetric, value: number) {
  const t = THRESHOLDS[metric];
  if (value <= t.good) return { text: "Good", color: "var(--positive)", bg: "var(--positive-soft)" };
  if (value <= t.poor) return { text: "Needs work", color: "var(--accent)", bg: "var(--accent-soft)" };
  return { text: "Poor", color: "var(--negative)", bg: "var(--negative-soft)" };
}

export default function WebsitePerformanceRoute() {
  const { websiteId } = useParams();
  const { website, activeVisitors, preset, setPreset, range } = useWebsiteContext(websiteId);
  const [metric, setMetric] = useState<CwvMetric>("lcp");
  const [stats, setStats] = useState<PerfStats | null>(null);
  const [chart, setChart] = useState<{ t: string; p50: number; p75: number; p95: number; count: number }[]>([]);
  const [paths, setPaths] = useState<{ name: string; p50: number; p75: number; p95: number; count: number }[]>([]);

  useEffect(() => {
    if (!websiteId) return;
    const q = { ...range, metric };
    void apiFetch<PerfStats>(`/api/websites/${websiteId}/performance/stats`, { query: q }).then(setStats).catch(() => {});
    void apiFetch<{ chart: typeof chart }>(`/api/websites/${websiteId}/performance/chart`, { query: q })
      .then((r) => setChart(r.chart ?? []))
      .catch(() => {});
    void apiFetch<typeof paths>(`/api/websites/${websiteId}/performance/metrics`, { query: { ...q, type: "path" } })
      .then((r) => setPaths(Array.isArray(r) ? r : []))
      .catch(() => {});
  }, [websiteId, metric, range.startAt, range.endAt]);

  if (!websiteId) return null;

  const fmt = (m: CwvMetric, v: number) => {
    const t = THRESHOLDS[m];
    return t.digits ? v.toFixed(t.digits) : `${Math.round(v)}${t.unit}`;
  };

  const maxP75 = Math.max(1, ...chart.map((c) => c.p75));

  return (
    <div className="space-y-4">
      <WebsiteHeader
        websiteId={websiteId}
        website={website}
        activeVisitors={activeVisitors}
        preset={preset}
        onPresetChange={setPreset}
        subtitle="Core Web Vitals"
      />

      <div className="grid grid-cols-2 gap-3 lg:grid-cols-5">
        {(Object.keys(THRESHOLDS) as CwvMetric[]).map((k) => {
          const val = stats?.[k]?.p75 ?? 0;
          const b = badgeFor(k, val);
          const active = metric === k;
          return (
            <button
              key={k}
              type="button"
              onClick={() => setMetric(k)}
              className={`venus-card p-4 text-left transition-colors ${
                active ? "border-[var(--accent)] ring-1 ring-[var(--accent)]" : ""
              }`}
            >
              <div className="flex items-center justify-between">
                <span className="text-xs font-bold uppercase text-[var(--ink-secondary)]">{k} p75</span>
                <span
                  className="rounded-full px-2 py-0.5 text-[10px] font-semibold"
                  style={{ color: b.color, backgroundColor: b.bg }}
                >
                  {b.text}
                </span>
              </div>
              <div className="mt-2 tabular-nums text-2xl font-bold">{fmt(k, val)}</div>
              <div className="mt-1 truncate text-[11px] text-[var(--ink-muted)]">{THRESHOLDS[k].label}</div>
            </button>
          );
        })}
      </div>

      <div className="venus-card p-5">
        <div className="mb-3 flex items-center justify-between">
          <h2 className="text-sm font-bold uppercase tracking-wide text-[var(--ink-secondary)]">
            {THRESHOLDS[metric].label} ({metric.toUpperCase()} p75 trend)
          </h2>
          <span className="tabular-nums text-xs text-[var(--ink-muted)]">
            {stats?.count ?? 0} samples
          </span>
        </div>
        <div className="flex h-44 items-end gap-1.5 border-b border-[var(--border-subtle)] pt-4">
          {chart.map((pt) => {
            const hPct = Math.max(4, (pt.p75 / maxP75) * 100);
            return (
              <div key={pt.t} className="group flex flex-1 flex-col items-center justify-end gap-1 h-full">
                <div
                  title={`${pt.t.slice(0, 10)}: p75 ${fmt(metric, pt.p75)}`}
                  className="w-full max-w-[24px] rounded-t-sm bg-[var(--chart-primary)] transition-opacity group-hover:opacity-80"
                  style={{ height: `${hPct}%` }}
                />
              </div>
            );
          })}
        </div>
      </div>

      <div className="venus-card overflow-hidden">
        <div className="border-b border-[var(--border-subtle)] px-5 py-3 text-sm font-bold">
          Slowest Paths by {metric.toUpperCase()} p75
        </div>
        <table className="w-full text-left text-xs">
          <thead>
            <tr className="border-b border-[var(--border-subtle)] bg-[var(--bg-muted)]/60 text-[var(--ink-secondary)]">
              <th className="px-4 py-2.5">Path</th>
              <th className="px-4 py-2.5 text-right">p50</th>
              <th className="px-4 py-2.5 text-right">p75</th>
              <th className="px-4 py-2.5 text-right">p95</th>
              <th className="px-4 py-2.5 text-right">Samples</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-[var(--border-subtle)]">
            {paths.map((row) => (
              <tr key={row.name} className="hover:bg-[var(--bg-muted)]/40">
                <td className="px-4 py-2 font-mono">{row.name}</td>
                <td className="px-4 py-2 text-right tabular-nums">{fmt(metric, row.p50)}</td>
                <td className="px-4 py-2 text-right tabular-nums font-bold text-[var(--accent)]">{fmt(metric, row.p75)}</td>
                <td className="px-4 py-2 text-right tabular-nums">{fmt(metric, row.p95)}</td>
                <td className="px-4 py-2 text-right tabular-nums text-[var(--ink-muted)]">{row.count}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
