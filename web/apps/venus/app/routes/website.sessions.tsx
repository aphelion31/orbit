import { useEffect, useState } from "react";
import { useParams } from "react-router";
import { KpiCard } from "~/components/Charts";
import { PersonAvatar } from "~/components/PersonAvatar";
import { WebsiteHeader, useWebsiteContext } from "~/components/WebsiteHeader";
import { apiFetch } from "~/lib/api";
import { countryLabel, formatCompact, formatDateTime, formatDuration } from "~/lib/format";

interface SessionItem {
  id: string;
  country?: string;
  browser?: string;
  os?: string;
  device?: string;
  views?: number;
  visits?: number;
  totaltime?: number;
  createdAt?: string;
  lastAt?: string;
}

export default function WebsiteSessionsRoute() {
  const { websiteId } = useParams();
  const { website, activeVisitors, preset, setPreset, range } = useWebsiteContext(websiteId);
  const [stats, setStats] = useState<{ pageviews: number; visitors: number; visits: number; countries: number; events: number } | null>(null);
  const [sessions, setSessions] = useState<SessionItem[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [activity, setActivity] = useState<{ createdAt: string; urlPath: string; eventName?: string }[]>([]);

  useEffect(() => {
    if (!websiteId) return;
    void apiFetch<typeof stats>(`/api/websites/${websiteId}/sessions/stats`, { query: range }).then(setStats).catch(() => {});
    void apiFetch<{ data: SessionItem[] }>(`/api/websites/${websiteId}/sessions`, {
      query: { ...range, pageSize: 25 },
    })
      .then((r) => setSessions(r.data ?? []))
      .catch(() => {});
  }, [websiteId, range.startAt, range.endAt]);

  async function openActivity(sid: string) {
    if (!websiteId) return;
    if (selected === sid) {
      setSelected(null);
      return;
    }
    setSelected(sid);
    const res = await apiFetch<{ createdAt: string; urlPath: string; eventName?: string }[]>(
      `/api/websites/${websiteId}/sessions/${sid}/activity`,
      { query: range },
    ).catch(() => []);
    setActivity(res);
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
        subtitle="Sessions"
      />

      <div className="grid grid-cols-2 gap-3 sm:grid-cols-5">
        <KpiCard label="Visitors" value={formatCompact(stats?.visitors)} />
        <KpiCard label="Visits" value={formatCompact(stats?.visits)} />
        <KpiCard label="Views" value={formatCompact(stats?.pageviews)} />
        <KpiCard label="Events" value={formatCompact(stats?.events)} />
        <KpiCard label="Countries" value={formatCompact(stats?.countries)} />
      </div>

      <div className="venus-card overflow-hidden">
        <table className="w-full text-left text-xs">
          <thead>
            <tr className="border-b border-[var(--border-subtle)] bg-[var(--bg-muted)]/60 text-[var(--ink-secondary)]">
              <th className="px-4 py-3">Session ID</th>
              <th className="px-4 py-3">Location</th>
              <th className="px-4 py-3">Browser / OS</th>
              <th className="px-4 py-3">Device</th>
              <th className="px-4 py-3">Views</th>
              <th className="px-4 py-3">Duration</th>
              <th className="px-4 py-3 text-right">Last seen</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-[var(--border-subtle)]">
            {sessions.map((s) => (
              <tr
                key={s.id}
                onClick={() => void openActivity(s.id)}
                className="cursor-pointer hover:bg-[var(--bg-muted)]/40"
              >
                <td className="px-4 py-2.5 font-mono text-[var(--accent)]"><span className="flex items-center gap-2"><PersonAvatar seed={s.id} />{s.id.slice(0, 8)}...</span></td>
                <td className="px-4 py-2.5">{s.country ? countryLabel(s.country) : "—"}</td>
                <td className="px-4 py-2.5">{[s.browser, s.os].filter(Boolean).join(" / ") || "—"}</td>
                <td className="px-4 py-2.5">{s.device || "desktop"}</td>
                <td className="px-4 py-2.5 tabular-nums font-semibold">{s.views ?? 1}</td>
                <td className="px-4 py-2.5 tabular-nums">{formatDuration(s.totaltime)}</td>
                <td className="px-4 py-2.5 text-right text-[var(--ink-muted)]">{formatDateTime(s.lastAt || s.createdAt)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      {selected && (
        <div className="venus-card p-4">
          <h3 className="mb-2 text-xs font-bold uppercase text-[var(--ink-muted)]">
            Session {selected.slice(0, 8)} Activity
          </h3>
          <div className="space-y-1 text-xs">
            {activity.map((a, idx) => (
              <div key={idx} className="flex justify-between rounded bg-[var(--bg-muted)]/60 px-3 py-1.5">
                <span className="font-mono">
                  {a.urlPath} {a.eventName ? `• [${a.eventName}]` : ""}
                </span>
                <span className="text-[var(--ink-muted)]">{formatDateTime(a.createdAt)}</span>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
