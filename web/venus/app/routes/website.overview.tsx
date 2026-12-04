import { useEffect, useState } from "react";
import { useParams } from "react-router";
import { KpiCard, MetricBarList, PageviewsBarChart, WeeklyHeatmap, type ChartPoint } from "~/components/Charts";
import { WebsiteHeader, useWebsiteContext } from "~/components/WebsiteHeader";
import { apiFetch } from "~/lib/api";
import { countryLabel, formatCompact, formatDuration, formatPercent } from "~/lib/format";

interface StatsResponse {
  pageviews: number;
  visitors: number;
  visits: number;
  bounces: number;
  totaltime: number;
  comparison?: {
    pageviews: number;
    visitors: number;
    visits: number;
    bounces: number;
    totaltime: number;
  };
}

function pctDiff(curr: number, prev: number | undefined): string | null {
  if (prev === undefined || prev === 0) return curr > 0 ? "+100%" : null;
  const pct = Math.round(((curr - prev) / prev) * 100);
  if (pct === 0) return "0%";
  return pct > 0 ? `+${pct}%` : `${pct}%`;
}

function TabPanel({
  title,
  tabs,
  activeTab,
  onTabChange,
  items,
  formatLabel,
}: {
  title: string;
  tabs: { id: string; label: string }[];
  activeTab: string;
  onTabChange: (id: string) => void;
  items: ChartPoint[];
  formatLabel?: (v: string) => string;
}) {
  return (
    <div className="venus-card p-5">
      <div className="mb-3 flex flex-wrap items-center justify-between gap-2 border-b border-[var(--border-subtle)] pb-2.5">
        <h2 className="text-base font-bold tracking-tight">{title}</h2>
        <div className="flex items-center gap-1 rounded-lg bg-[var(--bg-muted)] p-0.5 text-xs">
          {tabs.map((tab) => (
            <button
              key={tab.id}
              type="button"
              onClick={() => onTabChange(tab.id)}
              className={`rounded-md px-2.5 py-1 font-medium transition-colors ${
                activeTab === tab.id
                  ? "bg-[var(--bg-card)] text-[var(--ink-primary)] shadow-2xs"
                  : "text-[var(--ink-secondary)] hover:text-[var(--ink-primary)]"
              }`}
            >
              {tab.label}
            </button>
          ))}
        </div>
      </div>
      <MetricBarList title={tabs.find((t) => t.id === activeTab)?.label || title} items={items} formatLabel={formatLabel} />
    </div>
  );
}

export function WebsiteOverviewView({
  websiteId,
  shareToken,
}: {
  websiteId: string;
  shareToken?: string | null;
}) {
  const { website, activeVisitors, preset, setPreset, range } = useWebsiteContext(websiteId);
  const [stats, setStats] = useState<StatsResponse | null>(null);
  const [series, setSeries] = useState<{ pageviews: ChartPoint[]; sessions: ChartPoint[] }>({
    pageviews: [],
    sessions: [],
  });
  const [weekly, setWeekly] = useState<number[][]>([]);

  const [pagesTab, setPagesTab] = useState("path");
  const [sourcesTab, setSourcesTab] = useState("referrer");
  const [envTab, setEnvTab] = useState("browser");
  const [locTab, setLocTab] = useState("country");

  const [pagesData, setPagesData] = useState<ChartPoint[]>([]);
  const [sourcesData, setSourcesData] = useState<ChartPoint[]>([]);
  const [envData, setEnvData] = useState<ChartPoint[]>([]);
  const [locData, setLocData] = useState<ChartPoint[]>([]);
  const [eventsData, setEventsData] = useState<ChartPoint[]>([]);

  useEffect(() => {
    const q = { ...range, compare: "prev" };
    void apiFetch<StatsResponse>(`/api/websites/${websiteId}/stats`, { query: q, shareToken }).then(setStats).catch(() => {});
    void apiFetch<{ pageviews: ChartPoint[]; sessions: ChartPoint[] }>(
      `/api/websites/${websiteId}/pageviews`,
      { query: q, shareToken },
    )
      .then((res) => setSeries({ pageviews: res.pageviews ?? [], sessions: res.sessions ?? [] }))
      .catch(() => {});
    void apiFetch<number[][]>(`/api/websites/${websiteId}/sessions/weekly`, { query: range, shareToken })
      .then(setWeekly)
      .catch(() => {});
    void apiFetch<ChartPoint[]>(`/api/websites/${websiteId}/metrics`, {
      query: { ...range, type: "event", limit: 10 },
      shareToken,
    })
      .then(setEventsData)
      .catch(() => {});
  }, [websiteId, range.startAt, range.endAt, shareToken]);

  useEffect(() => {
    void apiFetch<ChartPoint[]>(`/api/websites/${websiteId}/metrics`, {
      query: { ...range, type: pagesTab, limit: 10 },
      shareToken,
    })
      .then(setPagesData)
      .catch(() => setPagesData([]));
  }, [websiteId, pagesTab, range.startAt, range.endAt, shareToken]);

  useEffect(() => {
    void apiFetch<ChartPoint[]>(`/api/websites/${websiteId}/metrics`, {
      query: { ...range, type: sourcesTab, limit: 10 },
      shareToken,
    })
      .then(setSourcesData)
      .catch(() => setSourcesData([]));
  }, [websiteId, sourcesTab, range.startAt, range.endAt, shareToken]);

  useEffect(() => {
    void apiFetch<ChartPoint[]>(`/api/websites/${websiteId}/metrics`, {
      query: { ...range, type: envTab, limit: 10 },
      shareToken,
    })
      .then(setEnvData)
      .catch(() => setEnvData([]));
  }, [websiteId, envTab, range.startAt, range.endAt, shareToken]);

  useEffect(() => {
    void apiFetch<ChartPoint[]>(`/api/websites/${websiteId}/metrics`, {
      query: { ...range, type: locTab, limit: 10 },
      shareToken,
    })
      .then(setLocData)
      .catch(() => setLocData([]));
  }, [websiteId, locTab, range.startAt, range.endAt, shareToken]);

  const visitors = stats?.visitors ?? 0;
  const visits = stats?.visits ?? 0;
  const views = stats?.pageviews ?? 0;
  const bounces = stats?.bounces ?? 0;
  const totaltime = stats?.totaltime ?? 0;
  const cmp = stats?.comparison;

  const bounceRate = visits > 0 ? (Math.min(visits, bounces) / visits) * 100 : 0;
  const prevBounce = cmp && cmp.visits > 0 ? (Math.min(cmp.visits, cmp.bounces) / cmp.visits) * 100 : 0;
  const avgDur = visits > 0 ? totaltime / visits : 0;
  const prevDur = cmp && cmp.visits > 0 ? cmp.totaltime / cmp.visits : 0;

  return (
    <div className="space-y-4">
      <WebsiteHeader
        websiteId={websiteId}
        website={website}
        activeVisitors={activeVisitors}
        preset={preset}
        onPresetChange={setPreset}
        readOnly={Boolean(shareToken)}
      />

      <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
        <KpiCard label="Visitors" value={formatCompact(visitors)} delta={pctDiff(visitors, cmp?.visitors)} />
        <KpiCard label="Visits" value={formatCompact(visits)} delta={pctDiff(visits, cmp?.visits)} />
        <KpiCard label="Views" value={formatCompact(views)} delta={pctDiff(views, cmp?.pageviews)} />
        <KpiCard
          label="Bounce rate"
          value={formatPercent(bounceRate)}
          delta={cmp ? pctDiff(Math.round(bounceRate), Math.round(prevBounce)) : null}
          reverseDelta
        />
        <KpiCard
          label="Visit duration"
          value={formatDuration(avgDur)}
          delta={cmp ? pctDiff(Math.round(avgDur), Math.round(prevDur)) : null}
        />
      </div>

      <div className="venus-card p-5">
        <PageviewsBarChart pageviews={series.pageviews} sessions={series.sessions} />
      </div>

      <div className="grid gap-4 lg:grid-cols-2">
        <TabPanel
          title="Pages"
          tabs={[
            { id: "path", label: "Path" },
            { id: "fullPath", label: "URL" },
            { id: "entry", label: "Entry" },
            { id: "exit", label: "Exit" },
          ]}
          activeTab={pagesTab}
          onTabChange={setPagesTab}
          items={pagesData}
        />
        <TabPanel
          title="Sources"
          tabs={[
            { id: "referrer", label: "Referrers" },
            { id: "channel", label: "Channels" },
          ]}
          activeTab={sourcesTab}
          onTabChange={setSourcesTab}
          items={sourcesData}
        />
        <TabPanel
          title="Environment"
          tabs={[
            { id: "browser", label: "Browsers" },
            { id: "os", label: "OS" },
            { id: "device", label: "Devices" },
          ]}
          activeTab={envTab}
          onTabChange={setEnvTab}
          items={envData}
        />
        <TabPanel
          title="Location"
          tabs={[
            { id: "country", label: "Countries" },
            { id: "region", label: "Regions" },
            { id: "city", label: "Cities" },
          ]}
          activeTab={locTab}
          onTabChange={setLocTab}
          items={locData}
          formatLabel={locTab === "country" ? countryLabel : undefined}
        />
      </div>

      <div className="grid gap-4 lg:grid-cols-3">
        <div className="venus-card p-5">
          <h2 className="mb-3 border-b border-[var(--border-subtle)] pb-2.5 text-base font-bold tracking-tight">
            Custom Events
          </h2>
          <MetricBarList title="Event" items={eventsData} />
        </div>
        <div className="venus-card p-5 lg:col-span-2">
          <h2 className="mb-3 border-b border-[var(--border-subtle)] pb-2.5 text-base font-bold tracking-tight">
            Traffic by Weekday & Hour
          </h2>
          <WeeklyHeatmap grid={weekly} />
        </div>
      </div>
    </div>
  );
}

export default function WebsiteOverviewRoute() {
  const { websiteId } = useParams();
  if (!websiteId) return null;
  return <WebsiteOverviewView websiteId={websiteId} />;
}
