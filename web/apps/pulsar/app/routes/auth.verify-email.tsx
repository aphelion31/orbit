import { useState } from "react";
import { Link, useNavigate } from "react-router";
import { AuthShell } from "~/components/next/AuthShell";
import { authResponse, syncSaturnSession } from "~/lib/api";

const inputCls =
  "block h-10 w-full rounded-lg border-0 bg-n-alpha-black2 px-3 py-2 text-sm text-n-slate-12 outline outline-1 outline-n-weak transition-colors placeholder:text-n-slate-10 hover:outline-n-slate-6 focus:outline-n-brand";

export default function VerifyEmailRoute() {
  const navigate = useNavigate();
  const [email, setEmail] = useState("");
  const [otpCode, setOtpCode] = useState("");
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  async function verifyOtp(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError("");
    setMessage("");
    try {
      const res = await fetch("/auth/verify_otp", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ email: email.trim(), otp_code: otpCode.trim() }),
      });
      if (res.headers.get("access-token")) {
        const profile = await authResponse(res);
        await syncSaturnSession();
        navigate(`/accounts/${profile.account_id}/conversations`, { replace: true });
        return;
      }
      const data = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(data.message || data.error || "OTP verification failed");
      setMessage(data.message || "Email berhasil diverifikasi.");
    } catch (err) {
      setError(err instanceof Error ? err.message : "OTP verification failed");
    } finally {
      setBusy(false);
    }
  }

  async function resendOtp() {
    if (!email.trim()) {
      setError("Masukkan email terlebih dahulu.");
      return;
    }
    setBusy(true);
    setError("");
    setMessage("");
    try {
      const res = await fetch("/auth/resend_otp", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ email: email.trim() }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(data.message || "Failed to resend OTP");
      setMessage(data.message || "Kode OTP baru sudah dikirim.");
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to resend OTP");
    } finally {
      setBusy(false);
    }
  }

  return (
    <AuthShell
      title="Verify your email (OTP)"
      subtitle={
        <Link className="text-n-brand hover:underline" to="/login">
          Back to sign in
        </Link>
      }
    >
      <form onSubmit={verifyOtp} className="space-y-4">
        <label className="block space-y-1.5">
          <span className="text-sm font-medium text-n-slate-12">Email</span>
          <input
            type="email"
            required
            autoFocus
            value={email}
            onChange={(e) => setEmail(e.target.value)}
            placeholder="you@company.com"
            className={inputCls}
          />
        </label>
        <label className="block space-y-1.5">
          <span className="text-sm font-medium text-n-slate-12">6-digit OTP code</span>
          <input
            required
            inputMode="numeric"
            maxLength={6}
            value={otpCode}
            onChange={(e) => setOtpCode(e.target.value.replace(/\D/g, "").slice(0, 6))}
            placeholder="123456"
            className={`${inputCls} font-mono tracking-[0.4em] text-center text-base`}
          />
        </label>
        {error && <p role="alert" className="text-sm text-n-ruby-11">{error}</p>}
        {message && <p role="status" className="text-sm text-n-teal-11">{message}</p>}
        <button
          type="submit"
          disabled={busy || otpCode.length !== 6}
          className="flex h-10 w-full items-center justify-center rounded-lg bg-n-brand px-4 text-sm font-medium text-accent-ink transition hover:bg-n-blue-10 disabled:opacity-50"
        >
          {busy ? "Verifying..." : "Verify OTP"}
        </button>
        <button
          type="button"
          disabled={busy}
          onClick={() => void resendOtp()}
          className="w-full text-center text-xs font-medium text-n-brand hover:underline disabled:opacity-50"
        >
          Resend OTP code
        </button>
      </form>
    </AuthShell>
  );
}
