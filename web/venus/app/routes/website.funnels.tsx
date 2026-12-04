import { useCallback, useEffect, useState, type FormEvent } from "react";
import { useParams } from "react-router";
import { Plus, Trash2 } from "lucide-react";
import { WebsiteHeader, useWebsiteContext } from "~/components/WebsiteHeader";
import { apiFetch } from "~/lib/api";
import { formatCompact } from "~/lib/format";

interface FunnelStepStat {
  type: string;
  value: string;
  visitors: number;
  dropoff?: number;
}

interface FunnelWithStats {
  id: string;
  name: string;
  description?: string;
  stats: FunnelStepStat[];
}

export default function WebsiteFunnelsRoute() {
  const { websiteId } = useParams();
  const { website, activeVisitors, preset, setPreset, range } = useWebsiteContext(websiteId);
  const [funnels, setFunnels] = useState<FunnelWithStats[]>([]);
  const [name, setName] = useState("");
  const [step1, setStep1] = useState("/");
  const [step2, setStep2] = useState("/pricing");
  const [step3, setStep3] = useState("checkout");

  const load = useCallback(async () => {
    if (!websiteId) return;
    const res = await apiFetch<FunnelWithStats[]>(`/api/websites/${websiteId}/funnels/stats`, {
      query: range,
    }).catch(() => []);
    setFunnels(Array.isArray(res) ? res : []);
  }, [websiteId, range.startAt, range.endAt]);

  useEffect(() => {
    void load();
  }, [load]);

  async function onCreate(e: FormEvent) {
    e.preventDefault();
    if (!websiteId) return;
    await apiFetch(`/api/websites/${websiteId}/funnels`, {
      method: "POST",
      body: {
        name,
        parameters: {
          window: 60,
          steps: [
            { type: step1.startsWith("/") ? "path" : "event", value: step1 },
            { type: step2.startsWith("/") ? "path" : "event", value: step2 },
            { type: step3.startsWith("/") ? "path" : "event", value: step3 },
          ],
        },
      },
    });
    setName("");
    await load();
  }

  async function onDelete(id: string) {
    if (!websiteId) return;
    await apiFetch(`/api/websites/${websiteId}/funnels/${id}`, { method: "DELETE" });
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
        subtitle="Funnels"
      />

      <form onSubmit={onCreate} className="venus-card grid gap-3 p-4 sm:grid-cols-5">
        <input
          required
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="Funnel name"
          className="venus-input px-3 py-2 text-xs"
        />
        <input value={step1} onChange={(e) => setStep1(e.target.value)} placeholder="Step 1 (/)" className="venus-input px-3 py-2 text-xs" />
        <input value={step2} onChange={(e) => setStep2(e.target.value)} placeholder="Step 2 (/pricing)" className="venus-input px-3 py-2 text-xs" />
        <input value={step3} onChange={(e) => setStep3(e.target.value)} placeholder="Step 3 (event or /path)" className="venus-input px-3 py-2 text-xs" />
        <button type="submit" className="venus-btn-primary inline-flex items-center justify-center gap-1.5 rounded-lg px-3 py-2 text-xs">
          <Plus className="h-3.5 w-3.5" />
          Add Funnel
        </button>
      </form>

      <div className="grid gap-4">
        {funnels.map((f) => {
          const first = Math.max(1, f.stats[0]?.visitors ?? 1);
          return (
            <div key={f.id} className="venus-card p-5">
              <div className="mb-4 flex items-center justify-between border-b border-[var(--border-subtle)] pb-2.5">
                <div>
                  <h2 className="text-base font-bold">{f.name}</h2>
                  {f.description && <p className="text-xs text-[var(--ink-muted)]">{f.description}</p>}
                </div>
                <button
                  type="button"
                  onClick={() => void onDelete(f.id)}
                  className="rounded p-1.5 text-[var(--ink-muted)] hover:bg-[var(--negative-soft)] hover:text-[var(--negative)]"
                >
                  <Trash2 className="h-4 w-4" />
                </button>
              </div>
              <div className="space-y-3">
                {f.stats.map((st, idx) => {
                  const pct = Math.round((st.visitors / first) * 100);
                  return (
                    <div key={idx} className="space-y-1">
                      <div className="flex items-center justify-between text-xs">
                        <span className="font-medium">
                          {idx + 1}. <span className="font-mono text-[var(--accent)]">{st.value}</span>{" "}
                          <span className="text-[var(--ink-muted)]">({st.type})</span>
                        </span>
                        <span className="tabular-nums font-semibold">
                          {formatCompact(st.visitors)} visitors • {pct}%
                        </span>
                      </div>
                      <div className="h-3 overflow-hidden rounded-full bg-[var(--bg-muted)]">
                        <div
                          className="h-full rounded-full bg-[var(--accent)]"
                          style={{ width: `${Math.max(2, pct)}%` }}
                        />
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
