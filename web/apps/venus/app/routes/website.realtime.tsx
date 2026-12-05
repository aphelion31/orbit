import { useEffect, useState } from "react";
import { useParams } from "react-router";
import { KpiCard, MetricBarList, PageviewsBarChart, type ChartPoint } from "~/components/Charts";
import { WebsiteHeader, useWebsiteContext } from "~/components/WebsiteHeader";
import { apiFetch } from "~/lib/api";
import { countryLabel, formatCompact, formatDateTime } from "~/lib/format";

interface RealtimeData {
  countries: Record<string, number>;
  urls: Record<string, number>;
  referrers: Record<string, number>;
  events: {
    sessionId: string;
    createdAt: string;
    urlPath: string;
    referrerDomain?: string;
    country?: string;
    browser?: string;
    eventName?: string;
    __type?: string;
  }[];
  series: { views: ChartPoint[]; visitors: ChartPoint[] };
  totals: { views: number; visitors: number; events: number; countries: number };
}

function toList(map: Record<string, number> | undefined): ChartPoint[] {
  if (!map) return [];
  return Object.entries(map)
    .map(([x, y]) => ({ x, y }))
    .sort((a, b) => b.y - a.y);
}

export default function WebsiteRealtimeRoute() {
  const { websiteId } = useParams();
  const { website, activeVisitors, preset, setPreset } = useWebsiteContext(websiteId);
  const [data, setData] = useState<RealtimeData | null>(null);

  useEffect(() => {
    if (!websiteId) return;
    let alive = true;
    const load = () => {
      void apiFetch<RealtimeData>(`/api/realtime/${websiteId}`)
        .then((res) => alive && setData(res))
        .catch(() => {});
    };
    load();
    const id = setInterval(load, 5000);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, [websiteId]);

  if (!websiteId) return null;

  return (
    <div className="space-y-4">
      <WebsiteHeader
        websiteId={websiteId}
        website={website}
        activeVisitors={activeVisitors}
        preset={preset}
        onPresetChange={setPreset}
        subtitle="Realtime • Last 30 min"
      />

      <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
        <KpiCard label="Views" value={formatCompact(data?.totals?.views)} />
        <KpiCard label="Visitors" value={formatCompact(data?.totals?.visitors)} />
        <KpiCard label="Events" value={formatCompact(data?.totals?.events)} />
        <KpiCard label="Countries" value={formatCompact(data?.totals?.countries)} />
      </div>

      <div className="venus-card p-5">
        <PageviewsBarChart
          pageviews={data?.series?.views ?? []}
          sessions={data?.series?.visitors ?? []}
          height={240}
        />
      </div>

      <div className="grid gap-4 lg:grid-cols-3">
        <div className="venus-card p-5">
          <h2 className="mb-3 border-b border-[var(--border-subtle)] pb-2 text-base font-bold">Top URLs</h2>
          <MetricBarList title="Path" items={toList(data?.urls)} />
        </div>
        <div className="venus-card p-5">
          <h2 className="mb-3 border-b border-[var(--border-subtle)] pb-2 text-base font-bold">Referrers</h2>
          <MetricBarList title="Domain" items={toList(data?.referrers)} />
        </div>
        <div className="venus-card p-5">
          <h2 className="mb-3 border-b border-[var(--border-subtle)] pb-2 text-base font-bold">Countries</h2>
          <MetricBarList title="Country" items={toList(data?.countries)} formatLabel={countryLabel} />
        </div>
      </div>

      <div className="venus-card overflow-hidden">
        <div className="border-b border-[var(--border-subtle)] px-5 py-3 text-sm font-bold">Activity Stream</div>
        <table className="w-full text-left text-xs">
          <thead>
            <tr className="border-b border-[var(--border-subtle)] bg-[var(--bg-muted)]/60 text-[var(--ink-secondary)]">
              <th className="px-4 py-2.5">Type</th>
              <th className="px-4 py-2.5">Path / Event</th>
              <th className="px-4 py-2.5">Location</th>
              <th className="px-4 py-2.5">Browser</th>
              <th className="px-4 py-2.5 text-right">Time</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-[var(--border-subtle)]">
            {(data?.events ?? []).slice(0, 25).map((ev, i) => (
              <tr key={ev.sessionId + ev.createdAt + i} className="hover:bg-[var(--bg-muted)]/40">
                <td className="px-4 py-2">
                  <span className="rounded bg-[var(--accent-soft)] px-2 py-0.5 font-semibold text-[var(--accent-active)] dark:text-[var(--accent-light)]">
                    {ev.eventName ? `event:${ev.eventName}` : "pageview"}
                  </span>
                </td>
                <td className="px-4 py-2 font-mono">{ev.urlPath}</td>
                <td className="px-4 py-2">{ev.country ? countryLabel(ev.country) : "—"}</td>
                <td className="px-4 py-2 text-[var(--ink-secondary)]">{ev.browser || "—"}</td>
                <td className="px-4 py-2 text-right text-[var(--ink-muted)]">{formatDateTime(ev.createdAt)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
