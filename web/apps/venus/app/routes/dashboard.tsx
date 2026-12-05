import { useEffect, useState } from "react";
import { Link } from "react-router";
import { ArrowRight, Calendar, Plus } from "lucide-react";
import { KpiCard, MiniSparkline, type ChartPoint } from "~/components/Charts";
import { WebsiteFavicon } from "~/components/WebsiteFavicon";
import { apiFetch } from "~/lib/api";
import { DATE_PRESETS, dateRangeToParams, formatCompact, formatDuration, formatPercent, type DatePreset } from "~/lib/format";

interface WebsiteRow {
  id: string;
  name: string;
  domain?: string;
}

interface WebsiteStats {
  pageviews: number;
  visitors: number;
  visits: number;
  bounces: number;
  totaltime: number;
}

interface SiteCardData {
  site: WebsiteRow;
  stats: WebsiteStats | null;
  active: number;
  series: ChartPoint[];
}

export default function DashboardRoute() {
  const [preset, setPreset] = useState<DatePreset>("30d");
  const [cards, setCards] = useState<SiteCardData[]>([]);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    let alive = true;
    const { startAt, endAt, unit, timezone } = dateRangeToParams(preset);
    setLoading(true);
    void (async () => {
      try {
        const res = await apiFetch<{ data: WebsiteRow[] }>("/api/websites", {
          query: { pageSize: 50 },
        });
        const sites = res.data ?? [];
        const detailed = await Promise.all(
          sites.map(async (site) => {
            const [stats, pv, act] = await Promise.all([
              apiFetch<WebsiteStats>(`/api/websites/${site.id}/stats`, {
                query: { startAt, endAt, unit, timezone },
              }).catch(() => null),
              apiFetch<{ pageviews: ChartPoint[] }>(`/api/websites/${site.id}/pageviews`, {
                query: { startAt, endAt, unit, timezone },
              }).catch(() => ({ pageviews: [] })),
              apiFetch<{ visitors: number }>(`/api/websites/${site.id}/active`).catch(() => ({
                visitors: 0,
              })),
            ]);
            return {
              site,
              stats,
              active: act.visitors ?? 0,
              series: pv.pageviews ?? [],
            };
          }),
        );
        if (alive) setCards(detailed);
      } finally {
        if (alive) setLoading(false);
      }
    })();
    return () => {
      alive = false;
    };
  }, [preset]);

  const totals = cards.reduce(
    (acc, c) => {
      if (!c.stats) return acc;
      acc.visitors += c.stats.visitors;
      acc.visits += c.stats.visits;
      acc.pageviews += c.stats.pageviews;
      acc.bounces += c.stats.bounces;
      acc.totaltime += c.stats.totaltime;
      return acc;
    },
    { visitors: 0, visits: 0, pageviews: 0, bounces: 0, totaltime: 0 },
  );

  const bounceRate = totals.visits > 0 ? (Math.min(totals.visits, totals.bounces) / totals.visits) * 100 : 0;
  const avgDuration = totals.visits > 0 ? totals.totaltime / totals.visits : 0;

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-2xl font-bold tracking-tight">Dashboard</h1>
          <p className="text-xs text-[var(--ink-muted)]">
            Portfolio-wide analytics across your monitored websites
          </p>
        </div>
        <div className="flex items-center gap-2">
          <div className="flex items-center gap-1.5 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-card)] px-2.5 py-1.5 text-xs">
            <Calendar className="h-3.5 w-3.5 text-[var(--accent)]" />
            <select
              value={preset}
              onChange={(e) => setPreset(e.target.value as DatePreset)}
              className="bg-transparent font-medium outline-none"
            >
              {DATE_PRESETS.map((p) => (
                <option key={p.value} value={p.value}>
                  {p.label}
                </option>
              ))}
            </select>
          </div>
          <Link
            to="/websites"
            className="venus-btn-primary inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs"
          >
            <Plus className="h-3.5 w-3.5" />
            Add website
          </Link>
        </div>
      </div>

      <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
        <KpiCard label="Visitors" value={formatCompact(totals.visitors)} />
        <KpiCard label="Visits" value={formatCompact(totals.visits)} />
        <KpiCard label="Views" value={formatCompact(totals.pageviews)} />
        <KpiCard label="Bounce rate" value={formatPercent(bounceRate)} />
        <KpiCard label="Visit duration" value={formatDuration(avgDuration)} />
      </div>

      {loading ? (
        <div className="venus-card p-10 text-center text-sm text-[var(--ink-muted)]">Loading websites...</div>
      ) : cards.length === 0 ? (
        <div className="venus-card p-10 text-center">
          <p className="text-sm text-[var(--ink-secondary)]">No websites yet.</p>
          <Link to="/websites" className="venus-btn-primary mt-3 inline-flex rounded-lg px-4 py-2 text-xs">
            Create your first website
          </Link>
        </div>
      ) : (
        <div className="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
          {cards.map(({ site, stats, active, series }) => (
            <Link
              key={site.id}
              to={`/websites/${site.id}?range=${preset}`}
              className="venus-card group flex flex-col justify-between p-5 transition-colors hover:border-[var(--accent)]"
            >
              <div>
                <div className="flex items-start justify-between gap-2">
                  <div className="flex items-center gap-2.5">
                    <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-[var(--accent-soft)] text-[var(--accent)]">
                      <WebsiteFavicon websiteId={site.id} domain={site.domain} size="md" />
                    </div>
                    <div>
                      <div className="font-semibold text-[var(--ink-primary)] group-hover:text-[var(--accent)]">
                        {site.name}
                      </div>
                      <div className="text-xs text-[var(--ink-muted)]">{site.domain || "—"}</div>
                    </div>
                  </div>
                  <span className="inline-flex items-center gap-1 rounded-full bg-[var(--bg-muted)] px-2 py-0.5 tabular-nums text-[11px] font-medium">
                    <span className="h-1.5 w-1.5 rounded-full bg-emerald-500" />
                    {active} live
                  </span>
                </div>

                <div className="mt-4">
                  <MiniSparkline points={series} />
                </div>
              </div>

              <div className="mt-4 flex items-center justify-between border-t border-[var(--border-subtle)] pt-3 text-xs">
                <div className="flex items-center gap-4 tabular-nums">
                  <span>
                    <strong className="text-[var(--ink-primary)]">{formatCompact(stats?.visitors)}</strong>{" "}
                    <span className="text-[var(--ink-muted)]">visitors</span>
                  </span>
                  <span>
                    <strong className="text-[var(--ink-primary)]">{formatCompact(stats?.pageviews)}</strong>{" "}
                    <span className="text-[var(--ink-muted)]">views</span>
                  </span>
                </div>
                <ArrowRight className="h-3.5 w-3.5 text-[var(--ink-muted)] transition-transform group-hover:translate-x-0.5 group-hover:text-[var(--accent)]" />
              </div>
            </Link>
          ))}
        </div>
      )}
    </div>
  );
}
