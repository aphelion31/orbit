import { useCallback, useEffect, useState } from "react";
import { klyroApi } from "~/lib/api";
import type {
  AnalyticsSummary,
  BreakdownItem,
  ClickEvent,
  TimeseriesPoint,
} from "~/lib/types";

const RANGES = [
  { id: "24h", label: "24 hours" },
  { id: "7d", label: "7 days" },
  { id: "30d", label: "30 days" },
  { id: "90d", label: "90 days" },
  { id: "all", label: "All time" },
];

export function AnalyticsView({
  linkId,
  heading,
  subheading,
}: {
  linkId?: string;
  heading: string;
  subheading?: string;
}) {
  const [range, setRange] = useState("30d");
  const [summary, setSummary] = useState<AnalyticsSummary | null>(null);
  const [points, setPoints] = useState<TimeseriesPoint[]>([]);
  const [countries, setCountries] = useState<BreakdownItem[]>([]);
  const [devices, setDevices] = useState<BreakdownItem[]>([]);
  const [referrers, setReferrers] = useState<BreakdownItem[]>([]);
  const [browsers, setBrowsers] = useState<BreakdownItem[]>([]);
  const [topLinks, setTopLinks] = useState<BreakdownItem[]>([]);
  const [events, setEvents] = useState<ClickEvent[]>([]);
  const [loading, setLoading] = useState(true);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [sum, ts, co, dv, rf, br, lk, ev] = await Promise.all([
        klyroApi.analyticsSummary(range, linkId),
        klyroApi.analyticsTimeseries(range, linkId),
        klyroApi.analyticsBreakdown(range, "country", linkId),
        klyroApi.analyticsBreakdown(range, "device", linkId),
        klyroApi.analyticsBreakdown(range, "referer", linkId),
        klyroApi.analyticsBreakdown(range, "browser", linkId),
        linkId
          ? Promise.resolve({ items: [] })
          : klyroApi.analyticsBreakdown(range, "link", undefined),
        klyroApi.analyticsEvents(linkId),
      ]);
      setSummary(sum);
      setPoints(ts.points);
      setCountries(co.items);
      setDevices(dv.items);
      setReferrers(rf.items);
      setBrowsers(br.items);
      setTopLinks(lk.items);
      setEvents(ev.events);
    } finally {
      setLoading(false);
    }
  }, [range, linkId]);

  useEffect(() => {
    load();
  }, [load]);

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold tracking-tight">{heading}</h1>
          {subheading && <p className="mt-0.5 text-xs text-[var(--ink-muted)]">{subheading}</p>}
        </div>

        <div className="inline-flex rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-card)] p-0.5">
          {RANGES.map((r) => (
            <button
              key={r.id}
              type="button"
              onClick={() => setRange(r.id)}
              className={`rounded-md px-2.5 py-1 text-xs font-medium transition-colors ${
                range === r.id
                  ? "bg-[var(--bg-muted)] text-[var(--ink-primary)]"
                  : "text-[var(--ink-muted)] hover:text-[var(--ink-primary)]"
              }`}
            >
              {r.label}
            </button>
          ))}
        </div>
      </div>

      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <KpiCard label="Total clicks" value={summary?.clicks ?? 0} />
        <KpiCard label="Unique visitors" value={summary?.unique_visitors ?? 0} />
        <KpiCard label="QR scans" value={summary?.qr_scans ?? 0} />
        <KpiCard label="Active links" value={summary?.active_links ?? 0} />
      </div>

      <div className="klyro-card p-5">
        <div className="mb-4 flex items-center justify-between">
          <h2 className="text-sm font-medium">Clicks over time</h2>
          {loading && <span className="text-xs text-[var(--ink-muted)]">Refreshing…</span>}
        </div>
        <TimeseriesChart points={points} />
      </div>

      <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
        <BreakdownCard title="Countries (Veyra GeoIP)" items={countries} />
        <BreakdownCard title="Referrers" items={referrers} />
        <BreakdownCard title="Devices" items={devices} />
        <BreakdownCard title="Browsers" items={browsers} />
      </div>

      {!linkId && <BreakdownCard title="Top performing links" items={topLinks} />}

      <div className="klyro-card overflow-hidden">
        <div className="border-b border-[var(--border-subtle)] px-5 py-3.5">
          <h2 className="text-sm font-medium">Recent clicks</h2>
        </div>
        <div className="overflow-x-auto">
          <table className="w-full text-left text-xs">
            <thead className="border-b border-[var(--border-subtle)] bg-[var(--bg-muted)]/50 text-[var(--ink-muted)]">
              <tr>
                <th className="px-4 py-2.5 font-medium">Time</th>
                <th className="px-4 py-2.5 font-medium">Link</th>
                <th className="px-4 py-2.5 font-medium">Location</th>
                <th className="px-4 py-2.5 font-medium">Client</th>
                <th className="px-4 py-2.5 font-medium">Referrer</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[var(--border-subtle)]">
              {events.length === 0 ? (
                <tr>
                  <td colSpan={5} className="px-4 py-8 text-center text-[var(--ink-muted)]">
                    No click events recorded in this period
                  </td>
                </tr>
              ) : (
                events.map((ev) => (
                  <tr key={ev.id} className="hover:bg-[var(--bg-muted)]/30">
                    <td className="whitespace-nowrap px-4 py-2.5 font-mono text-[11px] text-[var(--ink-muted)]">
                      {new Date(ev.clicked_at).toLocaleString()}
                    </td>
                    <td className="px-4 py-2.5 font-mono">
                      {ev.domain}/{ev.key}
                      {ev.is_qr && (
                        <span className="ml-1.5 rounded bg-[var(--accent-soft)] px-1.5 py-0.5 text-[10px] text-[var(--accent)]">
                          QR
                        </span>
                      )}
                    </td>
                    <td className="px-4 py-2.5 text-[var(--ink-secondary)]">
                      {[ev.city, ev.country].filter(Boolean).join(", ") || "Unknown"}
                    </td>
                    <td className="px-4 py-2.5 text-[var(--ink-secondary)]">
                      {ev.device} · {ev.os} · {ev.browser}
                    </td>
                    <td className="px-4 py-2.5 text-[var(--ink-muted)]">
                      {ev.referer_domain ?? "Direct"}
                    </td>
                  </tr>
                ))
              )}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
}

function KpiCard({ label, value }: { label: string; value: number }) {
  return (
    <div className="klyro-card px-5 py-4">
      <div className="text-xs text-[var(--ink-muted)]">{label}</div>
      <div className="mt-1.5 text-2xl font-semibold tabular-nums tracking-tight">
        {value.toLocaleString()}
      </div>
    </div>
  );
}

function TimeseriesChart({ points }: { points: TimeseriesPoint[] }) {
  if (points.length === 0) {
    return (
      <div className="flex h-48 items-center justify-center rounded-lg border border-dashed border-[var(--border-subtle)] text-xs text-[var(--ink-muted)]">
        No traffic recorded yet
      </div>
    );
  }
  const width = 760;
  const height = 190;
  const padX = 16;
  const padY = 16;
  const maxVal = Math.max(1, ...points.map((p) => p.clicks));
  const coords = points.map((p, i) => {
    const x =
      points.length === 1
        ? width / 2
        : padX + (i / (points.length - 1)) * (width - padX * 2);
    const y = height - padY - (p.clicks / maxVal) * (height - padY * 2);
    return { x, y, p };
  });
  const linePath = coords
    .map((c, i) => `${i === 0 ? "M" : "L"}${c.x.toFixed(1)},${c.y.toFixed(1)}`)
    .join(" ");
  const areaPath = `${linePath} L${coords[coords.length - 1].x.toFixed(1)},${height - padY} L${coords[0].x.toFixed(1)},${height - padY} Z`;

  return (
    <div>
      <svg viewBox={`0 0 ${width} ${height}`} className="h-52 w-full overflow-visible">
        <line
          x1={padX}
          y1={height - padY}
          x2={width - padX}
          y2={height - padY}
          stroke="var(--border-subtle)"
          strokeWidth="1"
        />
        <path d={areaPath} fill="var(--accent-soft)" />
        <path d={linePath} fill="none" stroke="var(--accent)" strokeWidth="2.2" />
        {coords.map((c, idx) => (
          <circle key={idx} cx={c.x} cy={c.y} r="3" fill="var(--accent)">
            <title>
              {new Date(c.p.bucket).toLocaleString()}: {c.p.clicks} clicks ({c.p.unique_visitors}{" "}
              unique)
            </title>
          </circle>
        ))}
      </svg>
      <div className="mt-2 flex justify-between font-mono text-[11px] text-[var(--ink-muted)]">
        <span>{new Date(points[0].bucket).toLocaleDateString()}</span>
        <span>Max {maxVal.toLocaleString()}</span>
        <span>{new Date(points[points.length - 1].bucket).toLocaleDateString()}</span>
      </div>
    </div>
  );
}

function BreakdownCard({ title, items }: { title: string; items: BreakdownItem[] }) {
  const max = Math.max(1, ...items.map((i) => i.clicks));
  return (
    <div className="klyro-card p-5">
      <h2 className="mb-3 text-sm font-medium">{title}</h2>
      {items.length === 0 ? (
        <p className="py-6 text-center text-xs text-[var(--ink-muted)]">No data</p>
      ) : (
        <div className="space-y-2.5">
          {items.map((item) => {
            const pct = Math.max(4, Math.round((item.clicks / max) * 100));
            return (
              <div key={item.label} className="space-y-1">
                <div className="flex items-center justify-between gap-3 text-xs">
                  <span className="truncate font-medium text-[var(--ink-secondary)]">
                    {item.label}
                  </span>
                  <span className="shrink-0 font-mono tabular-nums text-[var(--ink-primary)]">
                    {item.clicks.toLocaleString()}
                  </span>
                </div>
                <div className="h-1.5 overflow-hidden rounded-full bg-[var(--bg-muted)]">
                  <div
                    className="h-full rounded-full bg-[var(--accent)]"
                    style={{ width: `${pct}%` }}
                  />
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
