import { useCallback, useEffect, useState, type FormEvent } from "react";
import { Plus, Trash2, Users } from "lucide-react";
import { apiFetch } from "~/lib/api";

interface TeamRow {
  id: string;
  name: string;
  accessCode?: string;
}

export default function TeamsRoute() {
  const [teams, setTeams] = useState<TeamRow[]>([]);
  const [name, setName] = useState("");
  const [accessCode, setAccessCode] = useState("");

  const load = useCallback(async () => {
    const res = await apiFetch<{ data: TeamRow[] }>("/api/teams", { query: { pageSize: 50 } }).catch(() => ({ data: [] }));
    setTeams(res.data ?? []);
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  async function onCreate(e: FormEvent) {
    e.preventDefault();
    await apiFetch("/api/teams", { method: "POST", body: { name } });
    setName("");
    await load();
  }

  async function onJoin(e: FormEvent) {
    e.preventDefault();
    await apiFetch("/api/teams/join", { method: "POST", body: { accessCode } });
    setAccessCode("");
    await load();
  }

  async function onDelete(id: string) {
    await apiFetch(`/api/teams/${id}`, { method: "DELETE" });
    await load();
  }

  return (
    <div className="space-y-5">
      <div>
        <h1 className="text-2xl font-bold tracking-tight">Teams</h1>
        <p className="text-xs text-[var(--ink-muted)]">Collaborate across websites and shared boards</p>
      </div>

      <div className="grid gap-4 md:grid-cols-2">
        <form onSubmit={onCreate} className="venus-card flex gap-2 p-4">
          <input required value={name} onChange={(e) => setName(e.target.value)} placeholder="New team name" className="venus-input flex-1 px-3 py-2 text-xs" />
          <button type="submit" className="venus-btn-primary inline-flex items-center gap-1 rounded-lg px-3.5 py-2 text-xs">
            <Plus className="h-3.5 w-3.5" />
            Create
          </button>
        </form>
        <form onSubmit={onJoin} className="venus-card flex gap-2 p-4">
          <input required value={accessCode} onChange={(e) => setAccessCode(e.target.value)} placeholder="Access code" className="venus-input flex-1 px-3 py-2 text-xs" />
          <button type="submit" className="rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-muted)] px-3.5 py-2 text-xs font-semibold hover:border-[var(--accent)]">
            Join Team
          </button>
        </form>
      </div>

      <div className="venus-card divide-y divide-[var(--border-subtle)]">
        {teams.length === 0 ? (
          <div className="p-8 text-center text-xs text-[var(--ink-muted)]">No teams yet.</div>
        ) : (
          teams.map((t) => (
            <div key={t.id} className="flex items-center justify-between px-5 py-3 text-xs">
              <div className="flex items-center gap-2.5">
                <Users className="h-4 w-4 text-[var(--accent)]" />
                <span className="font-semibold text-[var(--ink-primary)]">{t.name}</span>
                {t.accessCode && (
                  <span className="rounded bg-[var(--bg-muted)] px-2 py-0.5 font-mono text-[11px] text-[var(--ink-secondary)]">
                    code: {t.accessCode}
                  </span>
                )}
              </div>
              <button type="button" onClick={() => void onDelete(t.id)} className="text-[var(--ink-muted)] hover:text-[var(--negative)]">
                <Trash2 className="h-4 w-4" />
              </button>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
