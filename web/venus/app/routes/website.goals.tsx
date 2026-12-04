import { useCallback, useEffect, useState, type FormEvent } from "react";
import { useParams } from "react-router";
import { Plus, Target, Trash2 } from "lucide-react";
import { WebsiteHeader, useWebsiteContext } from "~/components/WebsiteHeader";
import { apiFetch } from "~/lib/api";
import { formatCompact } from "~/lib/format";

interface GoalStat {
  id: string;
  name: string;
  parameters: { type: string; value: string };
  num: number;
  total: number;
}

export default function WebsiteGoalsRoute() {
  const { websiteId } = useParams();
  const { website, activeVisitors, preset, setPreset, range } = useWebsiteContext(websiteId);
  const [goals, setGoals] = useState<GoalStat[]>([]);
  const [name, setName] = useState("");
  const [kind, setKind] = useState("event");
  const [value, setValue] = useState("signup");

  const load = useCallback(async () => {
    if (!websiteId) return;
    const res = await apiFetch<GoalStat[]>(`/api/websites/${websiteId}/goals/stats`, {
      query: range,
    }).catch(() => []);
    setGoals(Array.isArray(res) ? res : []);
  }, [websiteId, range.startAt, range.endAt]);

  useEffect(() => {
    void load();
  }, [load]);

  async function onCreate(e: FormEvent) {
    e.preventDefault();
    if (!websiteId) return;
    await apiFetch(`/api/websites/${websiteId}/goals`, {
      method: "POST",
      body: { name, parameters: { type: kind, value } },
    });
    setName("");
    await load();
  }

  async function onDelete(id: string) {
    if (!websiteId) return;
    await apiFetch(`/api/websites/${websiteId}/goals/${id}`, { method: "DELETE" });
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
        subtitle="Goals"
      />

      <form onSubmit={onCreate} className="venus-card grid gap-3 p-4 sm:grid-cols-4">
        <input required value={name} onChange={(e) => setName(e.target.value)} placeholder="Goal name" className="venus-input px-3 py-2 text-xs" />
        <select value={kind} onChange={(e) => setKind(e.target.value)} className="venus-input px-3 py-2 text-xs">
          <option value="event">Event</option>
          <option value="path">Page path</option>
        </select>
        <input required value={value} onChange={(e) => setValue(e.target.value)} placeholder="signup or /checkout" className="venus-input px-3 py-2 text-xs" />
        <button type="submit" className="venus-btn-primary inline-flex items-center justify-center gap-1.5 rounded-lg px-3 py-2 text-xs">
          <Plus className="h-3.5 w-3.5" />
          Add Goal
        </button>
      </form>

      <div className="grid gap-4 md:grid-cols-2">
        {goals.map((g) => {
          const pct = g.total > 0 ? ((g.num / g.total) * 100).toFixed(1) : "0.0";
          return (
            <div key={g.id} className="venus-card p-5">
              <div className="flex items-start justify-between">
                <div className="flex items-center gap-2">
                  <Target className="h-4 w-4 text-[var(--accent)]" />
                  <div>
                    <div className="font-bold">{g.name}</div>
                    <div className="font-mono text-xs text-[var(--ink-muted)]">
                      {g.parameters?.type}: {g.parameters?.value}
                    </div>
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => void onDelete(g.id)}
                  className="rounded p-1 text-[var(--ink-muted)] hover:text-[var(--negative)]"
                >
                  <Trash2 className="h-4 w-4" />
                </button>
              </div>
              <div className="mt-4 flex items-baseline justify-between tabular-nums">
                <span className="text-2xl font-bold text-[var(--accent)]">{pct}%</span>
                <span className="text-xs text-[var(--ink-secondary)]">
                  {formatCompact(g.num)} / {formatCompact(g.total)} visitors
                </span>
              </div>
              <div className="mt-2 h-2 overflow-hidden rounded-full bg-[var(--bg-muted)]">
                <div className="h-full rounded-full bg-[var(--accent)]" style={{ width: `${Math.min(100, Number(pct))}%` }} />
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
