import { CheckCircle2, MailCheck, Plus, ShieldAlert, Trash2, UserCheck, XCircle } from "lucide-react";
import { useEffect, useState } from "react";
import { Link, useNavigate } from "react-router";
import { Button } from "~/components/ui";
import { api } from "~/lib/api";

type UserAccount = {
  account_id: number;
  account_name: string;
  role: string;
};

type UserRow = {
  id: number;
  name: string;
  email: string | null;
  type: string | null;
  confirmed: boolean;
  approval_status: string;
  accounts?: UserAccount[];
  sign_in_count: number;
};

type AccountOpt = { id: number; name: string };

export default function SuperAdminUsersRoute() {
  const nav = useNavigate();
  const [users, setUsers] = useState<UserRow[]>([]);
  const [accounts, setAccounts] = useState<AccountOpt[]>([]);
  const [statusFilter, setStatusFilter] = useState<string>("all");
  const [pendingCount, setPendingCount] = useState(0);
  const [smtpConfigured, setSmtpConfigured] = useState(true);
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [accountId, setAccountId] = useState<string>("");
  const [role, setRole] = useState<string>("agent");
  const [directVerify, setDirectVerify] = useState(true);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");

  async function load(filter = statusFilter) {
    setError("");
    try {
      const qs = filter === "all" ? "" : `?status=${encodeURIComponent(filter)}`;
      const [uRes, aRes] = await Promise.all([
        api<{
          payload: UserRow[];
          meta?: { pending_count?: number; smtp_configured?: boolean };
        }>(`/super_admin/api/users${qs}`),
        api<{ payload: AccountOpt[] }>("/super_admin/api/accounts"),
      ]);
      setUsers(uRes.payload ?? []);
      setPendingCount(uRes.meta?.pending_count ?? 0);
      setSmtpConfigured(uRes.meta?.smtp_configured ?? true);
      const accs = aRes.payload ?? [];
      setAccounts(accs);
      if (!accountId && accs.length > 0) {
        setAccountId(String(accs[0].id));
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : "Failed to load users");
    }
  }

  useEffect(() => {
    void load(statusFilter);
  }, [statusFilter]);

  async function createUser(e: React.FormEvent) {
    e.preventDefault();
    setError("");
    setNotice("");
    try {
      const isSuper = role === "SuperAdmin";
      await api("/super_admin/api/users", {
        method: "POST",
        json: {
          user: {
            name: name.trim(),
            email: email.trim(),
            password,
            type: isSuper ? "SuperAdmin" : null,
            account_id: accountId ? Number(accountId) : null,
            role: isSuper ? "administrator" : role,
            verified: directVerify,
          },
        },
      });
      setName("");
      setEmail("");
      setPassword("");
      setNotice(
        directVerify
          ? "User berhasil dibuat & langsung aktif (terverifikasi)."
          : "User dibuat. Kode OTP verifikasi dikirim ke email user.",
      );
      await load(statusFilter);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to create user");
    }
  }

  async function approveUser(u: UserRow) {
    setError("");
    setNotice("");
    try {
      await api(`/super_admin/api/users/${u.id}/approve`, {
        method: "POST",
        json: {
          verify_email: !u.confirmed,
          ...(u.accounts?.length ? {} : accountId ? { account_id: Number(accountId), role: "agent" } : {}),
        },
      });
      setNotice(`Akun ${u.email ?? u.name} disetujui.`);
      await load(statusFilter);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to approve user");
    }
  }

  async function rejectUser(u: UserRow) {
    setError("");
    setNotice("");
    try {
      await api(`/super_admin/api/users/${u.id}/reject`, { method: "POST" });
      setNotice(`Akun ${u.email ?? u.name} ditolak.`);
      await load(statusFilter);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to reject user");
    }
  }

  async function verifyUserEmail(u: UserRow) {
    setError("");
    setNotice("");
    try {
      await api(`/super_admin/api/users/${u.id}/verify_email`, { method: "POST" });
      setNotice(`Email ${u.email ?? u.name} ditandai terverifikasi.`);
      await load(statusFilter);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to verify email");
    }
  }

  async function impersonate(id: number) {
    const res = await api<{ session: Record<string, string>; user: { account_id?: number } }>(
      `/super_admin/api/users/${id}/impersonate`,
      { method: "POST" },
    );
    localStorage.setItem("pulsar.session", JSON.stringify(res.session));
    nav(`/accounts/${res.user.account_id ?? 1}/conversations`);
  }

  return (
    <div className="mx-auto max-w-6xl space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold text-ink">Users &amp; Approvals</h1>
          <p className="text-xs text-ink-3">
            Kelola role user, persetujuan pendaftaran mandiri, dan verifikasi email OTP.
          </p>
        </div>
        <div className="flex flex-wrap gap-1.5">
          {[
            { id: "all", label: "All" },
            { id: "pending", label: `Pending${pendingCount > 0 ? ` (${pendingCount})` : ""}` },
            { id: "approved", label: "Approved" },
            { id: "rejected", label: "Rejected" },
          ].map((tab) => (
            <button
              key={tab.id}
              type="button"
              onClick={() => setStatusFilter(tab.id)}
              className={`rounded-lg border px-3 py-1.5 text-xs font-medium transition-colors ${
                statusFilter === tab.id
                  ? "border-n-brand bg-n-brand text-accent-ink"
                  : "border-line bg-surface text-ink-2 hover:bg-raised"
              }`}
            >
              {tab.label}
            </button>
          ))}
        </div>
      </div>

      {!smtpConfigured && (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-amber-500/40 bg-amber-500/10 px-4 py-3 text-sm text-ink">
          <div className="flex items-center gap-2">
            <ShieldAlert size={16} className="shrink-0 text-amber-500" />
            <span>Email OTP Sender (SMTP) belum dikonfigurasi — OTP pendaftaran mandiri tidak terkirim lewat email.</span>
          </div>
          <Link
            to="/super_admin/configs?tab=email_otp"
            className="rounded-lg bg-n-brand px-3 py-1.5 text-xs font-medium text-accent-ink hover:opacity-90"
          >
            Setup Email OTP Sender
          </Link>
        </div>
      )}

      <form onSubmit={createUser} className="space-y-3 rounded-xl border border-line bg-surface p-4">
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-5">
          <input
            required
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="Full name"
            className="h-9 rounded-lg border border-line bg-bg px-3 text-sm"
          />
          <input
            required
            type="email"
            value={email}
            onChange={(e) => setEmail(e.target.value)}
            placeholder="Email"
            className="h-9 rounded-lg border border-line bg-bg px-3 text-sm"
          />
          <input
            required
            type="password"
            minLength={6}
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            placeholder="Password (min 6)"
            className="h-9 rounded-lg border border-line bg-bg px-3 text-sm"
          />
          <select
            aria-label="Account"
            value={accountId}
            onChange={(e) => setAccountId(e.target.value)}
            className="h-9 rounded-lg border border-line bg-bg px-3 text-sm text-ink"
          >
            <option value="">No account binding</option>
            {accounts.map((a) => (
              <option key={a.id} value={a.id}>
                {a.name}
              </option>
            ))}
          </select>
          <select
            aria-label="Role"
            value={role}
            onChange={(e) => setRole(e.target.value)}
            className="h-9 rounded-lg border border-line bg-bg px-3 text-sm text-ink"
          >
            <option value="agent">Agent</option>
            <option value="administrator">Administrator</option>
            <option value="SuperAdmin">SuperAdmin</option>
          </select>
        </div>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <label className="flex items-center gap-2 text-xs text-ink-2">
            <input
              type="checkbox"
              checked={directVerify}
              onChange={(e) => setDirectVerify(e.target.checked)}
            />
            Langsung verifikasi email &amp; aktifkan (tanpa OTP)
          </label>
          <Button type="submit">
            <Plus size={14} /> Create User
          </Button>
        </div>
      </form>

      {error && <p className="text-sm text-bad">{error}</p>}
      {notice && <p className="rounded-lg border border-n-teal-6 bg-n-teal-3/40 px-3 py-2 text-sm text-ink">{notice}</p>}

      <div className="overflow-x-auto rounded-xl border border-line bg-surface">
        <table className="w-full min-w-[720px] text-left text-sm">
          <thead className="border-b border-line bg-raised text-xs uppercase text-ink-3">
            <tr>
              <th className="px-4 py-3">User</th>
              <th className="px-4 py-3">Role / Accounts</th>
              <th className="px-4 py-3">Email OTP</th>
              <th className="px-4 py-3">Approval</th>
              <th className="px-4 py-3">Sign-ins</th>
              <th className="px-4 py-3 text-right">Actions</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-line">
            {users.map((u) => (
              <tr key={u.id}>
                <td className="px-4 py-3">
                  <div className="font-medium text-ink">{u.name}</div>
                  <div className="text-xs text-ink-3">{u.email}</div>
                </td>
                <td className="px-4 py-3 text-xs text-ink-2">
                  <div className="font-medium">{u.type || "User"}</div>
                  {u.accounts?.map((a) => (
                    <div key={a.account_id} className="text-[11px] text-ink-3">
                      {a.account_name} · {a.role}
                    </div>
                  ))}
                </td>
                <td className="px-4 py-3 text-xs">
                  {u.confirmed ? (
                    <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/15 px-2 py-0.5 font-medium text-emerald-500">
                      <MailCheck size={12} /> Verified
                    </span>
                  ) : (
                    <span className="inline-flex items-center gap-1 rounded-full bg-amber-500/15 px-2 py-0.5 font-medium text-amber-500">
                      Awaiting OTP
                    </span>
                  )}
                </td>
                <td className="px-4 py-3 text-xs">
                  {u.approval_status === "pending" ? (
                    <span className="inline-flex rounded-full bg-amber-500/15 px-2 py-0.5 font-medium text-amber-500">
                      Pending
                    </span>
                  ) : u.approval_status === "rejected" ? (
                    <span className="inline-flex rounded-full bg-rose-500/15 px-2 py-0.5 font-medium text-rose-500">
                      Rejected
                    </span>
                  ) : (
                    <span className="inline-flex rounded-full bg-emerald-500/15 px-2 py-0.5 font-medium text-emerald-500">
                      Approved
                    </span>
                  )}
                </td>
                <td className="px-4 py-3 font-mono text-xs">{u.sign_in_count}</td>
                <td className="px-4 py-3 text-right">
                  <div className="inline-flex flex-wrap justify-end gap-2.5">
                    {u.approval_status !== "approved" && (
                      <button
                        type="button"
                        onClick={() => void approveUser(u)}
                        className="inline-flex items-center gap-1 text-xs font-medium text-emerald-500 hover:underline"
                      >
                        <CheckCircle2 size={12} /> Approve
                      </button>
                    )}
                    {u.approval_status === "pending" && (
                      <button
                        type="button"
                        onClick={() => void rejectUser(u)}
                        className="inline-flex items-center gap-1 text-xs font-medium text-rose-500 hover:underline"
                      >
                        <XCircle size={12} /> Reject
                      </button>
                    )}
                    {!u.confirmed && (
                      <button
                        type="button"
                        onClick={() => void verifyUserEmail(u)}
                        className="inline-flex items-center gap-1 text-xs text-accent hover:underline"
                      >
                        <MailCheck size={12} /> Verify Email
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => void impersonate(u.id)}
                      className="inline-flex items-center gap-1 text-xs text-accent hover:underline"
                    >
                      <UserCheck size={12} /> Impersonate
                    </button>
                    <button
                      type="button"
                      onClick={async () => {
                        await api(`/super_admin/api/users/${u.id}`, { method: "DELETE" });
                        await load(statusFilter);
                      }}
                      className="inline-flex items-center gap-1 text-xs text-bad hover:underline"
                    >
                      <Trash2 size={12} /> Delete
                    </button>
                  </div>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
