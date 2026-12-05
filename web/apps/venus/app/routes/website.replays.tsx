import { useCallback, useEffect, useState } from "react";
import { useParams } from "react-router";
import { Bookmark, Play } from "lucide-react";
import { WebsiteHeader, useWebsiteContext } from "~/components/WebsiteHeader";
import { apiFetch } from "~/lib/api";
import { countryLabel, formatDateTime, formatDuration } from "~/lib/format";

interface ReplayRow {
  id: string;
  visitId: string;
  eventCount: number;
  chunkCount: number;
  duration: number;
  browser?: string;
  os?: string;
  country?: string;
  startedAt: string;
  isSaved: boolean;
}

export default function WebsiteReplaysRoute() {
  const { websiteId } = useParams();
  const { website, activeVisitors, preset, setPreset, range } = useWebsiteContext(websiteId);
  const [replays, setReplays] = useState<ReplayRow[]>([]);
  const [detail, setDetail] = useState<{ visitId: string; events: unknown[] } | null>(null);

  const load = useCallback(async () => {
    if (!websiteId) return;
    const res = await apiFetch<{ data: ReplayRow[] }>(`/api/websites/${websiteId}/replays`, {
      query: { ...range, pageSize: 25 },
    }).catch(() => ({ data: [] }));
    setReplays(res.data ?? []);
  }, [websiteId, range.startAt, range.endAt]);

  useEffect(() => {
    void load();
  }, [load]);

  async function inspect(visitId: string) {
    if (!websiteId) return;
    const res = await apiFetch<{ events: unknown[] }>(`/api/websites/${websiteId}/replays/${visitId}`).catch(
      () => ({ events: [] }),
    );
    setDetail({ visitId, events: res.events ?? [] });
  }

  async function saveReplay(visitId: string) {
    if (!websiteId) return;
    await apiFetch(`/api/websites/${websiteId}/replays/saved`, {
      method: "POST",
      body: { visitId, name: `Replay ${visitId.slice(0, 6)}` },
    });
    await load();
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
        subtitle="Session Replays"
      />

      <div className="venus-card overflow-hidden">
        <table className="w-full text-left text-xs">
          <thead>
            <tr className="border-b border-[var(--border-subtle)] bg-[var(--bg-muted)]/60 text-[var(--ink-secondary)]">
              <th className="px-4 py-3">Visit</th>
              <th className="px-4 py-3">Location</th>
              <th className="px-4 py-3">Browser / OS</th>
              <th className="px-4 py-3 text-right">Events</th>
              <th className="px-4 py-3 text-right">Duration</th>
              <th className="px-4 py-3 text-right">Started</th>
              <th className="px-4 py-3 text-right">Action</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-[var(--border-subtle)]">
            {replays.map((r) => (
              <tr key={r.visitId} className="hover:bg-[var(--bg-muted)]/40">
                <td className="px-4 py-2.5 font-mono text-[var(--accent)]">{r.visitId.slice(0, 8)}...</td>
                <td className="px-4 py-2.5">{r.country ? countryLabel(r.country) : "—"}</td>
                <td className="px-4 py-2.5">{[r.browser, r.os].filter(Boolean).join(" / ") || "—"}</td>
                <td className="px-4 py-2.5 text-right tabular-nums">{r.eventCount}</td>
                <td className="px-4 py-2.5 text-right tabular-nums">{formatDuration(r.duration)}</td>
                <td className="px-4 py-2.5 text-right text-[var(--ink-muted)]">{formatDateTime(r.startedAt)}</td>
                <td className="px-4 py-2.5 text-right">
                  <div className="inline-flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => void inspect(r.visitId)}
                      className="inline-flex items-center gap-1 rounded border border-[var(--border-subtle)] px-2.5 py-1 hover:border-[var(--accent)]"
                    >
                      <Play className="h-3 w-3 text-[var(--accent)]" />
                      Inspect
                    </button>
                    {!r.isSaved && (
                      <button
                        type="button"
                        onClick={() => void saveReplay(r.visitId)}
                        className="rounded p-1.5 text-[var(--ink-muted)] hover:text-[var(--accent)]"
                        title="Bookmark replay"
                      >
                        <Bookmark className="h-3.5 w-3.5" />
                      </button>
                    )}
                  </div>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      {detail && (
        <div className="venus-card p-5">
          <div className="mb-2 flex items-center justify-between">
            <h3 className="text-sm font-bold">
              rrweb Event Stream ({detail.events.length} events • visit {detail.visitId.slice(0, 8)})
            </h3>
            <button type="button" onClick={() => setDetail(null)} className="text-xs text-[var(--ink-muted)]">
              Close
            </button>
          </div>
          <pre className="max-h-72 overflow-auto rounded-lg bg-[var(--bg-muted)] p-3 font-mono text-[11px]">
            {JSON.stringify(detail.events.slice(0, 20), null, 2)}
          </pre>
        </div>
      )}
    </div>
  );
}
