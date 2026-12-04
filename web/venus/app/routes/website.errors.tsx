import { useCallback, useEffect, useState } from "react";
import { useParams } from "react-router";
import { KpiCard } from "~/components/Charts";
import { WebsiteHeader, useWebsiteContext } from "~/components/WebsiteHeader";
import { apiFetch } from "~/lib/api";
import { formatCompact, formatDateTime } from "~/lib/format";

interface ErrorIssue {
  id: string;
  title: string;
  status: string;
  occurrences: number;
  visits: number;
  lastSeen?: string;
}

export default function WebsiteErrorsRoute() {
  const { websiteId } = useParams();
  const { website, activeVisitors, preset, setPreset, range } = useWebsiteContext(websiteId);
  const [stats, setStats] = useState<{ issues: number; occurrences: number; unresolved: number; resolved: number } | null>(null);
  const [issues, setIssues] = useState<ErrorIssue[]>([]);
  const [selected, setSelected] = useState<ErrorIssue | null>(null);
  const [stackEvents, setStackEvents] = useState<{ message: string; stack?: string; browser?: string; urlPath?: string; createdAt: string }[]>([]);

  const load = useCallback(async () => {
    if (!websiteId) return;
    void apiFetch<typeof stats>(`/api/websites/${websiteId}/errors/stats`, { query: range }).then(setStats).catch(() => {});
    const res = await apiFetch<{ data: ErrorIssue[] }>(`/api/websites/${websiteId}/errors`, {
      query: { ...range, pageSize: 25 },
    }).catch(() => ({ data: [] }));
    setIssues(res.data ?? []);
  }, [websiteId, range.startAt, range.endAt]);

  useEffect(() => {
    void load();
  }, [load]);

  async function setStatus(issueId: string, status: string) {
    if (!websiteId) return;
    await apiFetch(`/api/websites/${websiteId}/errors/${issueId}`, {
      method: "POST",
      body: { status },
    });
    await load();
  }

  async function inspectIssue(issue: ErrorIssue) {
    if (!websiteId) return;
    setSelected(issue);
    const res = await apiFetch<{ data: typeof stackEvents }>(
      `/api/websites/${websiteId}/errors/${issue.id}/events`,
      { query: { ...range, pageSize: 5 } },
    ).catch(() => ({ data: [] }));
    setStackEvents(res.data ?? []);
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
        subtitle="Error Tracking"
      />

      <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
        <KpiCard label="Issues" value={formatCompact(stats?.issues)} />
        <KpiCard label="Occurrences" value={formatCompact(stats?.occurrences)} />
        <KpiCard label="Unresolved" value={formatCompact(stats?.unresolved)} />
        <KpiCard label="Resolved" value={formatCompact(stats?.resolved)} />
      </div>

      <div className="venus-card overflow-hidden">
        <table className="w-full text-left text-xs">
          <thead>
            <tr className="border-b border-[var(--border-subtle)] bg-[var(--bg-muted)]/60 text-[var(--ink-secondary)]">
              <th className="px-4 py-3">Issue</th>
              <th className="px-4 py-3">Status</th>
              <th className="px-4 py-3 text-right">Occurrences</th>
              <th className="px-4 py-3 text-right">Affected Visits</th>
              <th className="px-4 py-3 text-right">Last seen</th>
              <th className="px-4 py-3 text-right">Action</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-[var(--border-subtle)]">
            {issues.map((it) => (
              <tr key={it.id} className="hover:bg-[var(--bg-muted)]/40">
                <td className="px-4 py-2.5">
                  <button
                    type="button"
                    onClick={() => void inspectIssue(it)}
                    className="text-left font-mono font-semibold text-[var(--ink-primary)] hover:text-[var(--accent)]"
                  >
                    {it.title}
                  </button>
                </td>
                <td className="px-4 py-2.5">
                  <span className="rounded-full bg-[var(--accent-soft)] px-2 py-0.5 font-semibold capitalize">
                    {it.status}
                  </span>
                </td>
                <td className="px-4 py-2.5 text-right tabular-nums">{it.occurrences}</td>
                <td className="px-4 py-2.5 text-right tabular-nums">{it.visits}</td>
                <td className="px-4 py-2.5 text-right text-[var(--ink-muted)]">{formatDateTime(it.lastSeen)}</td>
                <td className="px-4 py-2.5 text-right">
                  {it.status === "unresolved" ? (
                    <button
                      type="button"
                      onClick={() => void setStatus(it.id, "resolved")}
                      className="rounded border border-[var(--border-subtle)] px-2 py-1 hover:border-[var(--accent)]"
                    >
                      Resolve
                    </button>
                  ) : (
                    <button
                      type="button"
                      onClick={() => void setStatus(it.id, "unresolved")}
                      className="rounded border border-[var(--border-subtle)] px-2 py-1 hover:border-[var(--accent)]"
                    >
                      Reopen
                    </button>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      {selected && (
        <div className="venus-card p-5">
          <div className="mb-3 flex items-center justify-between">
            <h3 className="font-mono text-sm font-bold">{selected.title}</h3>
            <button type="button" onClick={() => setSelected(null)} className="text-xs text-[var(--ink-muted)]">
              Close
            </button>
          </div>
          {stackEvents.map((ev, i) => (
            <pre key={i} className="overflow-x-auto rounded-lg bg-[var(--bg-muted)] p-3 font-mono text-xs text-[var(--ink-primary)]">
              {ev.stack || ev.message}
            </pre>
          ))}
        </div>
      )}
    </div>
  );
}
