import { useCallback, useEffect, useState, type FormEvent } from "react";
import { Link } from "react-router";
import { Globe, Plus, Shield, Users } from "lucide-react";
import { KpiCard } from "~/components/Charts";
import { PersonAvatar } from "~/components/PersonAvatar";
import { WebsiteFavicon } from "~/components/WebsiteFavicon";
import { apiFetch } from "~/lib/api";
import { formatDateTime } from "~/lib/format";

interface AdminUser {
  id: string;
  username: string;
  role: string;
  createdAt?: string;
  websiteCount?: number;
}

interface AdminWebsite {
  id: string;
  name: string;
  domain?: string;
  shareId?: string;
  createdAt?: string;
}

interface AdminTeam {
  id: string;
  name: string;
  createdAt?: string;
}

export default function AdminRoute() {
  const [tab, setTab] = useState<"users" | "websites" | "teams">("users");
  const [users, setUsers] = useState<AdminUser[]>([]);
  const [websites, setWebsites] = useState<AdminWebsite[]>([]);
  const [teams, setTeams] = useState<AdminTeam[]>([]);

  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [role, setRole] = useState("user");

  const load = useCallback(async () => {
    const [u, w, t] = await Promise.all([
      apiFetch<{ data: AdminUser[] }>("/api/admin/users", { query: { pageSize: 50 } }).catch(() => ({ data: [] })),
      apiFetch<{ data: AdminWebsite[] }>("/api/admin/websites", { query: { pageSize: 50 } }).catch(() => ({ data: [] })),
      apiFetch<{ data: AdminTeam[] }>("/api/admin/teams", { query: { pageSize: 50 } }).catch(() => ({ data: [] })),
    ]);
    setUsers(u.data ?? []);
    setWebsites(w.data ?? []);
    setTeams(t.data ?? []);
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  async function onCreateUser(e: FormEvent) {
    e.preventDefault();
    await apiFetch("/api/users", {
      method: "POST",
      body: { username, password, role },
    });
    setUsername("");
    setPassword("");
    await load();
  }

  return (
    <div className="space-y-5">
      <div className="flex items-center gap-2.5">
        <Shield className="h-6 w-6 text-[var(--accent)]" />
        <div>
          <h1 className="text-2xl font-bold tracking-tight">Instance Admin</h1>
          <p className="text-xs text-[var(--ink-muted)]">System-wide users, websites, and teams overview</p>
        </div>
      </div>

      <div className="grid grid-cols-3 gap-3">
        <KpiCard label="Total Users" value={String(users.length)} />
        <KpiCard label="Tracked Websites" value={String(websites.length)} />
        <KpiCard label="Teams" value={String(teams.length)} />
      </div>

      <div className="flex gap-1.5 border-b border-[var(--border-subtle)] pb-2 text-xs">
        {(
          [
            { id: "users", label: "Users", icon: <Users className="h-3.5 w-3.5" /> },
            { id: "websites", label: "Websites", icon: <Globe className="h-3.5 w-3.5" /> },
            { id: "teams", label: "Teams", icon: <Shield className="h-3.5 w-3.5" /> },
          ] as const
        ).map((t) => (
          <button
            key={t.id}
            type="button"
            onClick={() => setTab(t.id)}
            className={`inline-flex items-center gap-1.5 rounded-lg px-3.5 py-2 font-semibold ${
              tab === t.id ? "bg-[var(--accent)] text-[#14120F]" : "bg-[var(--bg-card)] text-[var(--ink-secondary)]"
            }`}
          >
            {t.icon}
            {t.label}
          </button>
        ))}
      </div>

      {tab === "users" && (
        <div className="space-y-4">
          <form onSubmit={onCreateUser} className="venus-card grid gap-3 p-4 sm:grid-cols-4">
            <input required value={username} onChange={(e) => setUsername(e.target.value)} placeholder="Username" className="venus-input px-3 py-2 text-xs" />
            <input required type="password" value={password} onChange={(e) => setPassword(e.target.value)} placeholder="Password" className="venus-input px-3 py-2 text-xs" />
            <select value={role} onChange={(e) => setRole(e.target.value)} className="venus-input px-3 py-2 text-xs">
              <option value="user">user</option>
              <option value="admin">admin</option>
              <option value="view-only">view-only</option>
            </select>
            <button type="submit" className="venus-btn-primary inline-flex items-center justify-center gap-1 rounded-lg px-3 py-2 text-xs">
              <Plus className="h-3.5 w-3.5" />
              Create User
            </button>
          </form>

          <div className="venus-card overflow-hidden">
            <table className="w-full text-left text-xs">
              <thead>
                <tr className="border-b border-[var(--border-subtle)] bg-[var(--bg-muted)]/60 text-[var(--ink-secondary)]">
                  <th className="px-4 py-3">Username</th>
                  <th className="px-4 py-3">Role</th>
                  <th className="px-4 py-3 text-right">Created</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[var(--border-subtle)]">
                {users.map((u) => (
                  <tr key={u.id} className="hover:bg-[var(--bg-muted)]/40">
                    <td className="px-4 py-3 font-semibold"><span className="flex items-center gap-2"><PersonAvatar seed={u.username} />{u.username}</span></td>
                    <td className="px-4 py-3">
                      <span className="rounded-full bg-[var(--accent-soft)] px-2 py-0.5 font-semibold">{u.role}</span>
                    </td>
                    <td className="px-4 py-3 text-right text-[var(--ink-muted)]">{formatDateTime(u.createdAt)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {tab === "websites" && (
        <div className="venus-card overflow-hidden">
          <table className="w-full text-left text-xs">
            <thead>
              <tr className="border-b border-[var(--border-subtle)] bg-[var(--bg-muted)]/60 text-[var(--ink-secondary)]">
                <th className="px-4 py-3">Website</th>
                <th className="px-4 py-3">Domain</th>
                <th className="px-4 py-3">Share</th>
                <th className="px-4 py-3 text-right">Created</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[var(--border-subtle)]">
              {websites.map((w) => (
                <tr key={w.id} className="hover:bg-[var(--bg-muted)]/40">
                  <td className="px-4 py-3 font-semibold">
                    <Link to={`/websites/${w.id}`} className="inline-flex items-center gap-2 hover:text-[var(--accent)]">
                      <WebsiteFavicon websiteId={w.id} domain={w.domain} size="sm" bare />
                      {w.name}
                    </Link>
                  </td>
                  <td className="px-4 py-3 text-[var(--ink-secondary)]">{w.domain || "—"}</td>
                  <td className="px-4 py-3 font-mono text-[var(--ink-muted)]">{w.shareId || "—"}</td>
                  <td className="px-4 py-3 text-right text-[var(--ink-muted)]">{formatDateTime(w.createdAt)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      {tab === "teams" && (
        <div className="venus-card overflow-hidden">
          <table className="w-full text-left text-xs">
            <thead>
              <tr className="border-b border-[var(--border-subtle)] bg-[var(--bg-muted)]/60 text-[var(--ink-secondary)]">
                <th className="px-4 py-3">Team</th>
                <th className="px-4 py-3 text-right">Created</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[var(--border-subtle)]">
              {teams.map((t) => (
                <tr key={t.id}>
                  <td className="px-4 py-3 font-semibold">{t.name}</td>
                  <td className="px-4 py-3 text-right text-[var(--ink-muted)]">{formatDateTime(t.createdAt)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}
