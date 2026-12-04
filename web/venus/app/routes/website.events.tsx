import { useEffect, useState } from "react";
import { useParams } from "react-router";
import { MetricBarList, PageviewsBarChart, type ChartPoint } from "~/components/Charts";
import { WebsiteHeader, useWebsiteContext } from "~/components/WebsiteHeader";
import { apiFetch } from "~/lib/api";
import { formatDateTime } from "~/lib/format";

interface EventRow {
  id: string;
  urlPath: string;
  eventName?: string;
  eventType?: number;
  referrerDomain?: string;
  createdAt: string;
}

export default function WebsiteEventsRoute() {
  const { websiteId } = useParams();
  const { website, activeVisitors, preset, setPreset, range } = useWebsiteContext(websiteId);
  const [series, setSeries] = useState<ChartPoint[]>([]);
  const [eventCounts, setEventCounts] = useState<ChartPoint[]>([]);
  const [events, setEvents] = useState<EventRow[]>([]);

  useEffect(() => {
    if (!websiteId) return;
    void apiFetch<ChartPoint[]>(`/api/websites/${websiteId}/events/series`, { query: range })
      .then((rows) => setSeries(Array.isArray(rows) ? rows : []))
      .catch(() => {});
    void apiFetch<{ eventName: string; total: number }[]>(`/api/websites/${websiteId}/event-data/events`, {
      query: range,
    })
      .then((rows) => setEventCounts((rows ?? []).map((r) => ({ x: r.eventName, y: r.total }))))
      .catch(() => {});
    void apiFetch<{ data: EventRow[] }>(`/api/websites/${websiteId}/events`, {
      query: { ...range, pageSize: 25 },
    })
      .then((r) => setEvents(r.data ?? []))
      .catch(() => {});
  }, [websiteId, range.startAt, range.endAt]);

  if (!websiteId) return null;

  return (
    <div className="space-y-4">
      <WebsiteHeader
        websiteId={websiteId}
        website={website}
        activeVisitors={activeVisitors}
        preset={preset}
        onPresetChange={setPreset}
        subtitle="Events"
      />

      <div className="grid gap-4 lg:grid-cols-3">
        <div className="venus-card p-5 lg:col-span-2">
          <h2 className="mb-2 text-sm font-bold">Custom Events Timeline</h2>
          <PageviewsBarChart pageviews={series} sessions={[]} height={220} />
        </div>
        <div className="venus-card p-5">
          <h2 className="mb-3 text-sm font-bold">Event Properties</h2>
          <MetricBarList title="Event Name" items={eventCounts} />
        </div>
      </div>

      <div className="venus-card overflow-hidden">
        <table className="w-full text-left text-xs">
          <thead>
            <tr className="border-b border-[var(--border-subtle)] bg-[var(--bg-muted)]/60 text-[var(--ink-secondary)]">
              <th className="px-4 py-2.5">Type / Name</th>
              <th className="px-4 py-2.5">Path</th>
              <th className="px-4 py-2.5">Referrer</th>
              <th className="px-4 py-2.5 text-right">Time</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-[var(--border-subtle)]">
            {events.map((ev) => (
              <tr key={ev.id} className="hover:bg-[var(--bg-muted)]/40">
                <td className="px-4 py-2">
                  <span className="rounded bg-[var(--accent-soft)] px-2 py-0.5 font-semibold text-[var(--accent-active)] dark:text-[var(--accent-light)]">
                    {ev.eventName || "pageview"}
                  </span>
                </td>
                <td className="px-4 py-2 font-mono">{ev.urlPath}</td>
                <td className="px-4 py-2 text-[var(--ink-secondary)]">{ev.referrerDomain || "direct"}</td>
                <td className="px-4 py-2 text-right text-[var(--ink-muted)]">{formatDateTime(ev.createdAt)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
