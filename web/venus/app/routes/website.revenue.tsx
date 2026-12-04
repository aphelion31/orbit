import { useEffect, useState } from "react";
import { useParams } from "react-router";
import { KpiCard, MetricBarList, type ChartPoint } from "~/components/Charts";
import { WebsiteHeader, useWebsiteContext } from "~/components/WebsiteHeader";
import { apiFetch } from "~/lib/api";
import { countryLabel, formatCompact, formatMoney } from "~/lib/format";

export default function WebsiteRevenueRoute() {
  const { websiteId } = useParams();
  const { website, activeVisitors, preset, setPreset, range } = useWebsiteContext(websiteId);
  const [stats, setStats] = useState<{ sum: number; count: number; average: number; unique_count: number; arpu: number } | null>(null);
  const [chart, setChart] = useState<{ x: string; t: string; y: number }[]>([]);
  const [byCountry, setByCountry] = useState<ChartPoint[]>([]);
  const [byChannel, setByChannel] = useState<ChartPoint[]>([]);

  useEffect(() => {
    if (!websiteId) return;
    const q = { ...range, currency: "USD" };
    void apiFetch<typeof stats>(`/api/websites/${websiteId}/revenue/stats`, { query: q }).then(setStats).catch(() => {});
    void apiFetch<{ chart: typeof chart }>(`/api/websites/${websiteId}/revenue/chart`, { query: q })
      .then((r) => setChart(r.chart ?? []))
      .catch(() => {});
    void apiFetch<{ name: string; value: number }[]>(`/api/websites/${websiteId}/revenue/metrics`, {
      query: { ...q, type: "country" },
    })
      .then((r) => setByCountry((r ?? []).map((x) => ({ x: x.name, y: Math.round(x.value) }))))
      .catch(() => {});
    void apiFetch<{ name: string; value: number }[]>(`/api/websites/${websiteId}/revenue/metrics`, {
      query: { ...q, type: "channel" },
    })
      .then((r) => setByChannel((r ?? []).map((x) => ({ x: x.name, y: Math.round(x.value) }))))
      .catch(() => {});
  }, [websiteId, range.startAt, range.endAt]);

  if (!websiteId) return null;

  const maxY = Math.max(1, ...chart.map((c) => c.y));

  return (
    <div className="space-y-4">
      <WebsiteHeader
        websiteId={websiteId}
        website={website}
        activeVisitors={activeVisitors}
        preset={preset}
        onPresetChange={setPreset}
        subtitle="Revenue (USD)"
      />

      <div className="grid grid-cols-2 gap-3 sm:grid-cols-5">
        <KpiCard label="Total Revenue" value={formatMoney(stats?.sum)} />
        <KpiCard label="Transactions" value={formatCompact(stats?.count)} />
        <KpiCard label="Avg Order Value" value={formatMoney(stats?.average)} />
        <KpiCard label="Paying Customers" value={formatCompact(stats?.unique_count)} />
        <KpiCard label="ARPU" value={formatMoney(stats?.arpu)} />
      </div>

      <div className="venus-card p-5">
        <h2 className="mb-3 text-sm font-bold">Revenue Over Time</h2>
        <div className="flex h-44 items-end gap-1.5 border-b border-[var(--border-subtle)] pt-4">
          {chart.map((pt, i) => (
            <div key={pt.t + pt.x + i} className="flex flex-1 flex-col items-center justify-end h-full">
              <div
                title={`${pt.t.slice(0, 10)} (${pt.x}): ${formatMoney(pt.y)}`}
                className="w-full max-w-[22px] rounded-t-sm bg-[var(--accent)]"
                style={{ height: `${Math.max(4, (pt.y / maxY) * 100)}%` }}
              />
            </div>
          ))}
        </div>
      </div>

      <div className="grid gap-4 lg:grid-cols-2">
        <div className="venus-card p-5">
          <h2 className="mb-3 text-sm font-bold">Revenue by Country ($)</h2>
          <MetricBarList title="Country" items={byCountry} formatLabel={countryLabel} />
        </div>
        <div className="venus-card p-5">
          <h2 className="mb-3 text-sm font-bold">Revenue by Channel ($)</h2>
          <MetricBarList title="Channel" items={byChannel} />
        </div>
      </div>
    </div>
  );
}
