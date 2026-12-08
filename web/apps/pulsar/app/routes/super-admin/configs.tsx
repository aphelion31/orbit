import { Mail, Send } from "lucide-react";
import { useEffect, useState } from "react";
import { useSearchParams } from "react-router";
import { Button } from "~/components/ui";
import { api } from "~/lib/api";

const CATEGORIES = [
  "email_otp",
  "general",
  "captain",
  "facebook",
  "instagram",
  "whatsapp_embedded",
  "tiktok",
  "slack",
  "linear",
  "stripe",
  "notion",
  "shopify",
  "google",
  "microsoft",
  "email",
  "internal",
];

type InstConfig = { id: number; name: string; value: unknown; locked: boolean };

export default function SuperAdminConfigsRoute() {
  const [searchParams, setSearchParams] = useSearchParams();
  const initialTab = searchParams.get("tab");
  const [category, setCategory] = useState(
    initialTab && CATEGORIES.includes(initialTab) ? initialTab : "email_otp",
  );
  const [keys, setKeys] = useState<string[]>([]);
  const [values, setValues] = useState<Record<string, string>>({});
  const [smtpPasswordSet, setSmtpPasswordSet] = useState(false);
  const [testEmail, setTestEmail] = useState("");
  const [testBusy, setTestBusy] = useState(false);
  const [allConfigs, setAllConfigs] = useState<InstConfig[]>([]);
  const [savedMsg, setSavedMsg] = useState("");
  const [error, setError] = useState("");

  async function loadCategory(cat: string) {
    setError("");
    try {
      const [appCfg, rawCfg] = await Promise.all([
        api<{ keys: string[]; values: Record<string, unknown>; smtp_password_set?: boolean }>(
          `/super_admin/api/app_config?config=${cat}`,
        ),
        api<{ payload: InstConfig[] }>("/super_admin/api/installation_configs"),
      ]);
      setKeys(appCfg.keys ?? []);
      setSmtpPasswordSet(Boolean(appCfg.smtp_password_set));
      const mapped: Record<string, string> = {};
      for (const k of appCfg.keys ?? []) {
        const v = appCfg.values?.[k];
        mapped[k] = v == null ? "" : String(v);
      }
      setValues(mapped);
      setAllConfigs(rawCfg.payload ?? []);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Failed to load app config");
    }
  }

  useEffect(() => {
    void loadCategory(category);
  }, [category]);

  function onSelectCategory(next: string) {
    setCategory(next);
    setSearchParams({ tab: next }, { replace: true });
    setSavedMsg("");
    setError("");
  }

  async function saveCategory(e: React.FormEvent) {
    e.preventDefault();
    setSavedMsg("");
    setError("");
    try {
      await api(`/super_admin/api/app_config?config=${category}`, {
        method: "POST",
        json: { app_config: values },
      });
      setSavedMsg(`Saved ${category.replace("_", " ")} settings.`);
      await loadCategory(category);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to save settings");
    }
  }

  async function sendTestOtp(e: React.FormEvent) {
    e.preventDefault();
    if (!testEmail.trim()) return;
    setTestBusy(true);
    setSavedMsg("");
    setError("");
    try {
      await api("/super_admin/api/email_otp/test", {
        method: "POST",
        json: { to: testEmail.trim() },
      });
      setSavedMsg(`Test OTP email sent to ${testEmail.trim()}.`);
    } catch (err) {
      setError(err instanceof Error ? err.message : "SMTP test failed");
    } finally {
      setTestBusy(false);
    }
  }

  return (
    <div className="mx-auto max-w-6xl space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-xl font-semibold text-ink">App &amp; Installation Configs</h1>
        <select
          aria-label="Config Category"
          value={category}
          onChange={(e) => onSelectCategory(e.target.value)}
          className="h-9 rounded-lg border border-line bg-surface px-3 text-sm capitalize text-ink"
        >
          {CATEGORIES.map((c) => (
            <option key={c} value={c}>
              {c === "email_otp" ? "Email OTP Sender (SMTP)" : c.replace("_", " ")}
            </option>
          ))}
        </select>
      </div>

      {category === "email_otp" && (
        <div className="rounded-xl border border-n-weak bg-surface p-4 text-xs text-ink-2 space-y-1">
          <div className="flex items-center gap-2 font-semibold text-ink">
            <Mail size={14} className="text-n-brand" />
            <span>Email OTP Sender (SMTP)</span>
          </div>
          <p>
            Dipakai untuk mengirim kode OTP 6 digit verifikasi email dan notifikasi persetujuan akun.
            Untuk internal CircleIT Stalwart gunakan host <code className="font-mono">circleitmail-stalwart</code> port{" "}
            <code className="font-mono">465</code>, <code className="font-mono">SMTP_TLS=true</code>,{" "}
            <code className="font-mono">SMTP_TLS_VERIFY=false</code>.
          </p>
        </div>
      )}

      {error && <p className="text-sm text-bad">{error}</p>}
      {savedMsg && (
        <p className="rounded-lg border border-n-teal-6 bg-n-teal-3/40 px-3 py-2 text-sm text-ink">
          {savedMsg}
        </p>
      )}

      <form onSubmit={saveCategory} className="space-y-4 rounded-xl border border-line bg-surface p-5">
        <div className="grid gap-4 sm:grid-cols-2">
          {keys.map((k) => {
            const isPassword = k === "SMTP_PASSWORD";
            return (
              <label
                key={k}
                className={`flex flex-col gap-1 text-xs font-medium text-ink-2${k === "BILLING_HELP" ? " sm:col-span-2" : ""}`}
              >
                <span>
                  {k}
                  {isPassword && smtpPasswordSet && (
                    <span className="ml-2 text-[11px] font-normal text-emerald-500">(saved)</span>
                  )}
                </span>
                {k === "BILLING_HELP" ? (
                  <textarea
                    rows={4}
                    value={values[k] ?? ""}
                    onChange={(e) => setValues({ ...values, [k]: e.target.value })}
                    placeholder='{"en": "Need help? Contact billing@example.com"}'
                    className="rounded-lg border border-line bg-bg p-3 font-mono text-sm text-ink"
                  />
                ) : (
                  <input
                    type={isPassword ? "password" : "text"}
                    placeholder={
                      isPassword && smtpPasswordSet
                        ? "Leave blank to keep saved password"
                        : undefined
                    }
                    value={values[k] ?? ""}
                    onChange={(e) => setValues({ ...values, [k]: e.target.value })}
                    className="h-9 rounded-lg border border-line bg-bg px-3 font-mono text-sm text-ink"
                  />
                )}
              </label>
            );
          })}
        </div>
        <div className="flex justify-end">
          <Button type="submit">
            Save {category === "email_otp" ? "Email OTP Sender" : `${category} Config`}
          </Button>
        </div>
      </form>

      {category === "email_otp" && (
        <form
          onSubmit={sendTestOtp}
          className="flex flex-wrap items-end gap-3 rounded-xl border border-line bg-surface p-4"
        >
          <label className="flex min-w-60 flex-1 flex-col gap-1 text-xs font-medium text-ink-2">
            Send Test OTP Email
            <input
              type="email"
              required
              value={testEmail}
              onChange={(e) => setTestEmail(e.target.value)}
              placeholder="admin@circleit.dev"
              className="h-9 rounded-lg border border-line bg-bg px-3 text-sm text-ink"
            />
          </label>
          <Button type="submit" disabled={testBusy}>
            <Send size={14} /> {testBusy ? "Sending..." : "Send Test OTP"}
          </Button>
        </form>
      )}

      <div className="overflow-x-auto rounded-xl border border-line bg-surface">
        <table className="w-full min-w-[560px] text-left text-sm">
          <thead className="border-b border-line bg-raised text-xs uppercase text-ink-3">
            <tr>
              <th className="px-4 py-3">Key</th>
              <th className="px-4 py-3">Value</th>
              <th className="px-4 py-3">Locked</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-line">
            {allConfigs.map((c) => (
              <tr key={c.id}>
                <td className="px-4 py-2.5 font-mono text-xs text-ink">{c.name}</td>
                <td className="px-4 py-2.5 font-mono text-xs text-ink-2">{JSON.stringify(c.value)}</td>
                <td className="px-4 py-2.5 text-xs text-ink-3">{c.locked ? "Yes" : "No"}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
