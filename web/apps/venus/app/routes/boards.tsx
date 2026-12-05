import { useCallback, useEffect, useState, type FormEvent } from "react";
import { Copy, LayoutDashboard, Plus, Trash2 } from "lucide-react";
import { apiFetch } from "~/lib/api";
import { formatDateTime } from "~/lib/format";

interface BoardRow {
  id: string;
  name: string;
  type: string;
  description?: string;
  createdAt?: string;
}

export default function BoardsRoute() {
  const [boards, setBoards] = useState<BoardRow[]>([]);
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");

  const load = useCallback(async () => {
    const res = await apiFetch<{ data: BoardRow[] }>("/api/boards", { query: { pageSize: 50 } }).catch(() => ({ data: [] }));
    setBoards(res.data ?? []);
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  async function onCreate(e: FormEvent) {
    e.preventDefault();
    await apiFetch("/api/boards", {
      method: "POST",
      body: { name, type: "mixed", description, parameters: { widgets: [] } },
    });
    setName("");
    setDescription("");
    await load();
  }

  async function onClone(id: string) {
    await apiFetch(`/api/boards/${id}/clone`, { method: "POST" });
    await load();
  }

  async function onDelete(id: string) {
    await apiFetch(`/api/boards/${id}`, { method: "DELETE" });
    await load();
  }

  return (
    <div className="space-y-5">
      <div>
        <h1 className="text-2xl font-bold tracking-tight">Boards</h1>
        <p className="text-xs text-[var(--ink-muted)]">Custom multi-metric analytical boards</p>
      </div>

      <form onSubmit={onCreate} className="venus-card grid gap-3 p-4 sm:grid-cols-3">
        <input required value={name} onChange={(e) => setName(e.target.value)} placeholder="Board title" className="venus-input px-3 py-2 text-xs" />
        <input value={description} onChange={(e) => setDescription(e.target.value)} placeholder="Description (optional)" className="venus-input px-3 py-2 text-xs" />
        <button type="submit" className="venus-btn-primary inline-flex items-center justify-center gap-1.5 rounded-lg px-3 py-2 text-xs">
          <Plus className="h-3.5 w-3.5" />
          New Board
        </button>
      </form>

      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
        {boards.map((b) => (
          <div key={b.id} className="venus-card flex flex-col justify-between p-5">
            <div>
              <div className="flex items-center gap-2">
                <LayoutDashboard className="h-4 w-4 text-[var(--accent)]" />
                <span className="font-bold">{b.name}</span>
              </div>
              <p className="mt-1 text-xs text-[var(--ink-secondary)]">{b.description || b.type}</p>
            </div>
            <div className="mt-4 flex items-center justify-between border-t border-[var(--border-subtle)] pt-3 text-xs text-[var(--ink-muted)]">
              <span>{formatDateTime(b.createdAt)}</span>
              <div className="flex items-center gap-2">
                <button type="button" onClick={() => void onClone(b.id)} title="Clone" className="hover:text-[var(--accent)]">
                  <Copy className="h-3.5 w-3.5" />
                </button>
                <button type="button" onClick={() => void onDelete(b.id)} title="Delete" className="hover:text-[var(--negative)]">
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
