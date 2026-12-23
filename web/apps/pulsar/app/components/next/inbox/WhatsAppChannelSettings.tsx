import { useCallback, useEffect, useRef, useState } from "react";
import { Link } from "react-router";
import Button from "~/components/next/Button";
import { hasAppSecret, WhatsappAppSecret } from "~/components/next/inbox/WhatsappAppSecret";
import { acct, api } from "~/lib/api";
import { t } from "~/lib/i18n";

export type WaWebStatus = {
  inbox_id?: number;
  channel_id?: number;
  provider?: string;
  state: string;
  connected: boolean;
  qr_code?: string | null;
  qr_svg?: string | null;
  qr_expires_at?: number | null;
  pair_code?: string | null;
  phone_number?: string | null;
  push_name?: string | null;
  last_error?: string | null;
  anti_spam?: {
    broadcast_blocked: boolean;
    max_outbound_per_minute: number;
    max_outbound_per_hour: number;
    max_new_contacts_per_hour: number;
    min_delay_ms: number;
  };
};

type Props = {
  accountId: number;
  inbox: {
    id: number;
    name: string;
    phone_number?: string | null;
    provider?: string | null;
    provider_config?: Record<string, unknown> | null;
  };
  onUpdated: (next: never) => void;
};

export default function WhatsAppChannelSettings({ accountId, inbox, onUpdated }: Props) {
  const base = acct(accountId);
  const isWeb = inbox.provider === "whatsapp_web";

  const [status, setStatus] = useState<WaWebStatus | null>(null);
  const [pairPhone, setPairPhone] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");

  // Cloud switch form
  const [showCloudSwitch, setShowCloudSwitch] = useState(false);
  const [wabaId, setWabaId] = useState("");
  const [phoneNumberId, setPhoneNumberId] = useState("");
  const [accessToken, setAccessToken] = useState("");
  const [appSecret, setAppSecret] = useState("");
  const [preview, setPreview] = useState<{
    display_phone_number?: string;
    suggested_inbox_name?: string;
  } | null>(null);

  // Cloud manual webhook status
  const [webhookStatus, setWebhookStatus] = useState<{
    callback_configured?: boolean;
    subscription_verified?: boolean;
    callback_url?: string;
  } | null>(null);
  const [copiedField, setCopiedField] = useState<string | null>(null);
  const autoStartedInboxRef = useRef<number | null>(null);

  const fetchStatus = useCallback(async () => {
    if (!isWeb) return;
    try {
      const s = await api<WaWebStatus>(`${base}/whatsapp/web/${inbox.id}/status`);
      setStatus(s);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Failed to load WhatsApp QR status");
    }
  }, [base, inbox.id, isWeb]);

  useEffect(() => {
    if (!isWeb) return;
    void fetchStatus();
  }, [fetchStatus, isWeb]);

  useEffect(() => {
    if (
      !isWeb ||
      !status ||
      status.connected ||
      status.qr_svg ||
      status.state !== "disconnected" ||
      autoStartedInboxRef.current === inbox.id
    ) {
      return;
    }
    autoStartedInboxRef.current = inbox.id;
    void api<WaWebStatus>(`${base}/whatsapp/web/${inbox.id}/reconnect`, {
      method: "POST",
      json: {},
    })
      .then((next) => setStatus(next))
      .catch(() => {});
  }, [base, inbox.id, isWeb, status]);

  useEffect(() => {
    if (!isWeb || status?.connected) return;
    const timer = setInterval(() => {
      void fetchStatus();
    }, 2500);
    return () => clearInterval(timer);
  }, [fetchStatus, isWeb, status?.connected]);

  async function copyText(key: string, value: string) {
    try {
      await navigator.clipboard.writeText(value);
      setCopiedField(key);
      setTimeout(() => setCopiedField(null), 1800);
    } catch {
      // ignore clipboard errors
    }
  }

  async function handleReconnect(withPairCode: boolean) {
    setLoading(true);
    setError("");
    setNotice("");
    try {
      const next = await api<WaWebStatus>(`${base}/whatsapp/web/${inbox.id}/reconnect`, {
        method: "POST",
        json: withPairCode && pairPhone.trim() ? { pair_phone: pairPhone.trim() } : {},
      });
      setStatus(next);
      setNotice(
        withPairCode && pairPhone.trim()
          ? "Generating 8-digit WhatsApp pairing code..."
          : "Refreshing WhatsApp QR session..."
      );
    } catch (e) {
      setError(e instanceof Error ? e.message : "Reconnect failed");
    } finally {
      setLoading(false);
    }
  }

  async function handleLogout() {
    setLoading(true);
    setError("");
    setNotice("");
    try {
      const next = await api<WaWebStatus>(`${base}/whatsapp/web/${inbox.id}/logout`, {
        method: "POST",
      });
      setStatus(next);
      setNotice("Device unlinked. Scan a new QR code or switch to Meta Cloud API.");
    } catch (e) {
      setError(e instanceof Error ? e.message : "Logout failed");
    } finally {
      setLoading(false);
    }
  }

  async function handlePreviewCloud() {
    setLoading(true);
    setError("");
    try {
      const prev = await api<{ display_phone_number?: string; suggested_inbox_name?: string }>(
        `${base}/whatsapp/manual/preview`,
        {
          method: "POST",
          json: {
            waba_id: wabaId.trim(),
            phone_number_id: phoneNumberId.trim(),
            access_token: accessToken.trim(),
          },
        }
      );
      setPreview(prev);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Meta Cloud validation failed");
    } finally {
      setLoading(false);
    }
  }

  async function handleSwitchToCloud(e: React.FormEvent) {
    e.preventDefault();
    setLoading(true);
    setError("");
    setNotice("");
    try {
      const updated = await api<Record<string, unknown>>(
        `${base}/whatsapp/web/${inbox.id}/switch_to_cloud`,
        {
          method: "POST",
          json: {
            waba_id: wabaId.trim(),
            phone_number_id: phoneNumberId.trim(),
            access_token: accessToken.trim(),
            app_secret: appSecret.trim(),
          },
        }
      );
      onUpdated(updated as never);
      setShowCloudSwitch(false);
      setNotice("Switched to Meta WhatsApp Cloud API. Existing conversations and Orbit Backlog links preserved.");
    } catch (e) {
      setError(e instanceof Error ? e.message : "Switch to Meta Cloud API failed");
    } finally {
      setLoading(false);
    }
  }

  async function saveAppSecret(secret: string) {
    setLoading(true);
    setError("");
    setNotice("");
    try {
      const updated = await api<Record<string, unknown>>(`${base}/inboxes/${inbox.id}`, {
        method: "PATCH",
        json: { channel: { provider_config: { app_secret: secret } } },
      });
      onUpdated(updated as never);
      setNotice(t("INBOX_MGMT.EDIT.API.SUCCESS_MESSAGE"));
    } catch (e) {
      setError(e instanceof Error ? e.message : t("INBOX_MGMT.EDIT.API.ERROR_MESSAGE"));
    } finally {
      setLoading(false);
    }
  }

  const qrImgSrc = status?.qr_svg
    ? `data:image/svg+xml;charset=utf-8,${encodeURIComponent(status.qr_svg)}`
    : null;

  const webhookCallbackUrl =
    webhookStatus?.callback_url ||
    (typeof window !== "undefined" && inbox.phone_number
      ? `${window.location.origin}/webhooks/whatsapp/${inbox.phone_number}`
      : inbox.phone_number
        ? `/webhooks/whatsapp/${inbox.phone_number}`
        : "—");
  const webhookVerifyToken = String(inbox.provider_config?.webhook_verify_token ?? "—");

  return (
    <div className="grid w-full min-w-0 max-w-2xl gap-6">
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-n-weak bg-n-solid-1 p-4">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-medium text-n-slate-12">
              {isWeb ? "WhatsApp Biasa (Scan QR · Linked Device)" : "WhatsApp Cloud API (Meta)"}
            </span>
            <span
              className={`rounded-full px-2.5 py-0.5 text-xs font-medium ${
                isWeb
                  ? status?.connected
                    ? "bg-n-teal-3 text-n-teal-11"
                    : "bg-n-amber-3 text-n-amber-11"
                  : "bg-n-blue-3 text-n-blue-11"
              }`}
            >
              {isWeb ? (status?.connected ? "Connected" : status?.state || "waiting") : "Meta Cloud"}
            </span>
          </div>
          <p className="mt-1 text-xs text-n-slate-11">
            {isWeb
              ? status?.phone_number || inbox.phone_number
                ? `Linked number: ${status?.phone_number || inbox.phone_number}${
                    status?.push_name ? ` (${status.push_name})` : ""
                  }`
                : "Not linked yet — scan QR code from WhatsApp → Linked Devices."
              : `Connected number: ${inbox.phone_number || "—"}`}
          </p>
        </div>
        <Link to={`/accounts/${accountId}/settings/inboxes/new/whatsapp`}>
          <Button outline slate sm label="+ Add WhatsApp Account" />
        </Link>
      </div>

      {isWeb ? (
        <>
          <div className="rounded-xl border border-n-weak bg-n-solid-1 p-5">
            <h3 className="text-sm font-semibold text-n-slate-12">Device Pairing</h3>
            {status?.connected ? (
              <div className="mt-3 flex flex-wrap items-center justify-between gap-3">
                <p className="text-sm text-n-slate-11">
                  Active Linked Device session on{" "}
                  <strong className="text-n-slate-12">{status.phone_number}</strong>.
                </p>
                <div className="flex gap-2">
                  <Button
                    outline
                    slate
                    sm
                    disabled={loading}
                    onClick={() => handleReconnect(false)}
                    label="Reconnect"
                  />
                  <Button
                    ruby
                    sm
                    disabled={loading}
                    onClick={handleLogout}
                    label="Unlink Device"
                  />
                </div>
              </div>
            ) : (
              <div className="mt-4 grid grid-cols-1 gap-4 sm:grid-cols-[240px_1fr]">
                <div className="flex flex-col items-center justify-center rounded-xl border border-n-weak bg-white p-4">
                  {qrImgSrc ? (
                    <img
                      src={qrImgSrc}
                      alt="WhatsApp QR Code"
                      className="aspect-square w-full max-w-[224px]"
                    />
                  ) : (
                    <div className="flex aspect-square w-full max-w-[224px] items-center justify-center text-center text-xs text-n-slate-11">
                      Waiting for WhatsApp QR code...
                    </div>
                  )}
                </div>
                <div className="flex min-w-0 flex-col justify-between gap-3 text-sm">
                  <div>
                    <p className="font-medium text-n-slate-12">Scan via WhatsApp on your phone:</p>
                    <ol className="mt-2 list-decimal space-y-1 pl-4 text-xs text-n-slate-11">
                      <li>Open WhatsApp → Settings / Menu → Linked Devices</li>
                      <li>Tap Link a Device and scan this QR code</li>
                      <li>Or request an 8-digit pairing code below</li>
                    </ol>
                    {status?.pair_code && (
                      <div className="mt-3 rounded-lg border border-n-brand bg-n-blue-2 px-3 py-2 font-mono text-base font-semibold tracking-widest text-n-blue-11">
                        {status.pair_code}
                      </div>
                    )}
                    {status?.last_error && (
                      <p className="mt-2 text-xs text-n-ruby-11">{status.last_error}</p>
                    )}
                  </div>
                  <div className="flex flex-col gap-2">
                    <div className="flex flex-col gap-2 sm:flex-row">
                      <input
                        value={pairPhone}
                        onChange={(e) => setPairPhone(e.target.value)}
                        placeholder="6281234567890 (optional pair code)"
                        className="h-9 min-w-0 flex-1 rounded-lg border border-n-weak bg-n-background px-3 font-mono text-xs"
                      />
                      <Button
                        outline
                        slate
                        sm
                        disabled={loading || !pairPhone.trim()}
                        onClick={() => handleReconnect(true)}
                        label="Pair Code"
                      />
                    </div>
                    <div className="flex flex-wrap gap-2">
                      <Button
                        solid
                        blue
                        sm
                        disabled={loading}
                        onClick={() => handleReconnect(false)}
                        label="Refresh QR"
                      />
                      <Button
                        outline
                        slate
                        sm
                        disabled={loading}
                        onClick={() => void fetchStatus()}
                        label="Check Status"
                      />
                    </div>
                  </div>
                </div>
              </div>
            )}
          </div>

          <div className="rounded-xl border border-n-weak bg-n-solid-1 p-5">
            <h3 className="text-sm font-semibold text-n-slate-12">Anti-Spam & Ban Protection</h3>
            <p className="mt-1 text-xs text-n-slate-11">
              To prevent WhatsApp number bans on Linked Device sessions, mass broadcasts and
              campaigns are blocked and outbound bursts are throttled automatically:
            </p>
            <div className="mt-3 grid grid-cols-2 gap-2 text-xs sm:grid-cols-4">
              <div className="rounded-lg border border-n-weak bg-n-background p-2.5">
                <div className="text-n-slate-10">Broadcasts</div>
                <div className="mt-0.5 font-semibold text-n-ruby-11">Blocked</div>
              </div>
              <div className="rounded-lg border border-n-weak bg-n-background p-2.5">
                <div className="text-n-slate-10">Per Minute</div>
                <div className="mt-0.5 font-semibold text-n-slate-12">
                  Max {status?.anti_spam?.max_outbound_per_minute ?? 15} msg
                </div>
              </div>
              <div className="rounded-lg border border-n-weak bg-n-background p-2.5">
                <div className="text-n-slate-10">Per Hour</div>
                <div className="mt-0.5 font-semibold text-n-slate-12">
                  Max {status?.anti_spam?.max_outbound_per_hour ?? 120} msg
                </div>
              </div>
              <div className="rounded-lg border border-n-weak bg-n-background p-2.5">
                <div className="text-n-slate-10">Cold Chats / Hr</div>
                <div className="mt-0.5 font-semibold text-n-slate-12">
                  Max {status?.anti_spam?.max_new_contacts_per_hour ?? 5}
                </div>
              </div>
            </div>
          </div>

          <div className="rounded-xl border border-n-weak bg-n-solid-1 p-5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <h3 className="text-sm font-semibold text-n-slate-12">
                  Upgrade / Switch to Meta WhatsApp Cloud API
                </h3>
                <p className="mt-0.5 text-xs text-n-slate-11">
                  Already have a Meta WABA? Switch this inbox in-place — all CS chats, contacts, and
                  Orbit Backlog links stay intact.
                </p>
              </div>
              <Button
                outline
                slate
                sm
                type="button"
                onClick={() => setShowCloudSwitch((v) => !v)}
                label={showCloudSwitch ? "Hide" : "Switch to Meta Cloud"}
              />
            </div>
            {showCloudSwitch && (
              <form onSubmit={handleSwitchToCloud} className="mt-4 grid gap-3">
                <div className="rounded-lg border border-n-weak bg-n-background p-3 text-xs text-n-slate-11">
                  Salin <strong>WABA ID</strong>, <strong>Phone Number ID</strong>, dan{" "}
                  <strong>Permanent Access Token</strong> dari{" "}
                  <strong>Meta Developer Console → WhatsApp → API Setup</strong>.
                </div>
                <label className="grid gap-1 text-xs">
                  <span className="font-medium text-n-slate-12">WABA ID</span>
                  <input
                    required
                    value={wabaId}
                    onChange={(e) => setWabaId(e.target.value)}
                    placeholder="WhatsApp Business Account ID (WABA ID)"
                    className="h-10 w-full min-w-0 rounded-lg border border-n-weak bg-n-background px-3 font-mono text-sm"
                  />
                </label>
                <label className="grid gap-1 text-xs">
                  <span className="font-medium text-n-slate-12">Phone Number ID</span>
                  <input
                    required
                    value={phoneNumberId}
                    onChange={(e) => setPhoneNumberId(e.target.value)}
                    placeholder="Phone Number ID"
                    className="h-10 w-full min-w-0 rounded-lg border border-n-weak bg-n-background px-3 font-mono text-sm"
                  />
                </label>
                <label className="grid gap-1 text-xs">
                  <span className="font-medium text-n-slate-12">Permanent Access Token</span>
                  <input
                    required
                    value={accessToken}
                    onChange={(e) => setAccessToken(e.target.value)}
                    placeholder="Permanent Access Token"
                    className="h-10 w-full min-w-0 rounded-lg border border-n-weak bg-n-background px-3 font-mono text-sm"
                  />
                </label>
                <label className="grid gap-1 text-xs">
                  <span className="font-medium text-n-slate-12">App Secret (optional)</span>
                  <input
                    value={appSecret}
                    onChange={(e) => setAppSecret(e.target.value)}
                    placeholder="App Secret (recommended for webhook verification)"
                    className="h-10 w-full min-w-0 rounded-lg border border-n-weak bg-n-background px-3 font-mono text-sm"
                  />
                </label>
                {preview && (
                  <div className="rounded-lg border border-n-teal-6 bg-n-teal-2 p-2.5 text-xs text-n-teal-11">
                    Verified: {preview.display_phone_number} ({preview.suggested_inbox_name})
                  </div>
                )}
                <div className="flex flex-wrap justify-end gap-2">
                  <Button
                    outline
                    slate
                    sm
                    type="button"
                    disabled={loading || !wabaId.trim() || !phoneNumberId.trim() || !accessToken.trim()}
                    onClick={handlePreviewCloud}
                    label="Preview & Verify"
                  />
                  <Button
                    solid
                    blue
                    sm
                    type="submit"
                    isLoading={loading}
                    label="Switch to Meta Cloud API"
                  />
                </div>
              </form>
            )}
          </div>
        </>
      ) : (
        <div className="rounded-xl border border-n-weak bg-n-solid-1 p-5 text-sm">
          <h3 className="font-semibold text-n-slate-12">Meta Cloud API Configuration</h3>
          <dl className="mt-3 grid gap-2 text-xs">
            <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 border-b border-n-weak py-1.5">
              <dt className="text-n-slate-10">WABA ID</dt>
              <dd className="break-all font-mono text-n-slate-12">
                {String(inbox.provider_config?.business_account_id ?? "—")}
              </dd>
            </div>
            <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 border-b border-n-weak py-1.5">
              <dt className="text-n-slate-10">Phone Number ID</dt>
              <dd className="break-all font-mono text-n-slate-12">
                {String(inbox.provider_config?.phone_number_id ?? "—")}
              </dd>
            </div>
            <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 border-b border-n-weak py-1.5">
              <dt className="text-n-slate-10">Webhook Callback URL</dt>
              <dd className="flex min-w-0 items-center gap-2">
                <span className="break-all font-mono text-n-slate-12">{webhookCallbackUrl}</span>
                {webhookCallbackUrl !== "—" && (
                  <button
                    type="button"
                    onClick={() => void copyText("callback", webhookCallbackUrl)}
                    className="shrink-0 rounded border border-n-weak px-2 py-0.5 text-[11px] font-medium text-n-blue-11 hover:bg-n-alpha-2"
                  >
                    {copiedField === "callback" ? "Copied" : "Copy"}
                  </button>
                )}
              </dd>
            </div>
            <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 border-b border-n-weak py-1.5">
              <dt className="text-n-slate-10">Webhook Verify Token</dt>
              <dd className="flex min-w-0 items-center gap-2">
                <span className="break-all font-mono text-n-slate-12">{webhookVerifyToken}</span>
                {webhookVerifyToken !== "—" && (
                  <button
                    type="button"
                    onClick={() => void copyText("verify", webhookVerifyToken)}
                    className="shrink-0 rounded border border-n-weak px-2 py-0.5 text-[11px] font-medium text-n-blue-11 hover:bg-n-alpha-2"
                  >
                    {copiedField === "verify" ? "Copied" : "Copy"}
                  </button>
                )}
              </dd>
            </div>
          </dl>
          {inbox.provider_config?.source === "manual_setup_v2" ? (
            <div className="mt-4 flex flex-wrap items-center gap-2">
              <Button
                outline
                slate
                sm
                disabled={loading}
                onClick={async () => {
                  setLoading(true);
                  setError("");
                  try {
                    const st = await api<typeof webhookStatus>(
                      `${base}/whatsapp/manual/${inbox.id}/webhook_status`
                    );
                    setWebhookStatus(st);
                  } catch (e) {
                    setError(e instanceof Error ? e.message : "Webhook check failed");
                  } finally {
                    setLoading(false);
                  }
                }}
                label="Check Webhook Status"
              />
              <Button
                solid
                blue
                sm
                disabled={loading}
                onClick={async () => {
                  setLoading(true);
                  setError("");
                  try {
                    const st = await api<typeof webhookStatus>(
                      `${base}/whatsapp/manual/${inbox.id}/setup_webhook`,
                      { method: "POST" }
                    );
                    setWebhookStatus(st);
                    setNotice("Meta webhook subscription updated.");
                  } catch (e) {
                    setError(e instanceof Error ? e.message : "Webhook setup failed");
                  } finally {
                    setLoading(false);
                  }
                }}
                label="Re-subscribe Webhook"
              />
            </div>
          ) : (
            <p className="mt-4 text-xs text-n-slate-11">
              Configured via Embedded Signup. Gunakan Webhook Callback URL &amp; Verify Token di atas
              pada Meta Developer Dashboard bila perlu verifikasi ulang.
            </p>
          )}
          <div className="mt-4 border-t border-n-weak pt-4">
            <WhatsappAppSecret
              key={inbox.id}
              saved={hasAppSecret(inbox.provider_config ?? undefined)}
              busy={loading}
              onSave={saveAppSecret}
            />
          </div>
          {webhookStatus && (
            <p className="mt-3 text-xs text-n-slate-11">
              Callback: {webhookStatus.callback_configured ? "Configured" : "Not configured"} ·
              Subscription: {webhookStatus.subscription_verified ? "Verified" : "Pending"}
            </p>
          )}
        </div>
      )}

      {notice && <p role="status" className="text-sm text-n-teal-11">{notice}</p>}
      {error && <p role="alert" className="text-sm text-n-ruby-11">{error}</p>}
    </div>
  );
}
