import { Clock, MailCheck } from "lucide-react";
import { useState } from "react";
import { Link, useNavigate } from "react-router";
import { AuthShell } from "~/components/next/AuthShell";
import { authResponse, syncSaturnSession } from "~/lib/api";

const inputCls =
  "block h-10 w-full rounded-lg border-0 bg-n-alpha-black2 px-3 py-2 text-sm text-n-slate-12 outline outline-1 outline-n-weak transition-colors placeholder:text-n-slate-10 hover:outline-n-slate-6 focus:outline-n-brand";

export default function SignupRoute() {
  const navigate = useNavigate();
  const [step, setStep] = useState<"register" | "otp" | "pending">("register");
  const [email, setEmail] = useState("");
  const [otpCode, setOtpCode] = useState("");
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);

  async function submit(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const f = new FormData(e.currentTarget);
    const password = String(f.get("password") ?? "");
    const confirm = String(f.get("password_confirmation") ?? "");
    if (password !== confirm) {
      setError("Passwords do not match");
      return;
    }
    const targetEmail = String(f.get("email") ?? "").trim();
    setBusy(true);
    setError("");
    setMessage("");
    try {
      const res = await fetch("/api/v1/accounts", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          account_name: String(f.get("account_name") ?? ""),
          user_full_name: String(f.get("user_full_name") ?? ""),
          email: targetEmail,
          password,
        }),
      });
      if (res.headers.get("access-token")) {
        const profile = await authResponse(res);
        await syncSaturnSession();
        navigate(`/accounts/${profile.account_id}/conversations`, { replace: true });
        return;
      }
      const data = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(data.message || data.error || "Sign up failed");
      setEmail(data.email || targetEmail);
      if (data.requires_otp) {
        setStep("otp");
        setMessage(
          data.smtp_configured
            ? `Kode OTP 6 digit sudah dikirim ke ${data.email || targetEmail}.`
            : "Akun dibuat. Hubungi SuperAdmin jika SMTP belum aktif, atau masukkan kode OTP jika sudah diterima.",
        );
      } else {
        setMessage(data.message || "Account created.");
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : "Sign up failed");
    } finally {
      setBusy(false);
    }
  }

  async function verifyOtp(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError("");
    setMessage("");
    try {
      const res = await fetch("/auth/verify_otp", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ email, otp_code: otpCode.trim() }),
      });
      if (res.headers.get("access-token")) {
        const profile = await authResponse(res);
        await syncSaturnSession();
        navigate(`/accounts/${profile.account_id}/conversations`, { replace: true });
        return;
      }
      const data = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(data.message || data.error || "OTP verification failed");
      if (data.approval_status === "pending") {
        setStep("pending");
        setMessage(data.message || "Email terverifikasi! Menunggu persetujuan SuperAdmin.");
      } else {
        navigate("/login", { replace: true });
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : "OTP verification failed");
    } finally {
      setBusy(false);
    }
  }

  async function resendOtp() {
    if (!email) return;
    setBusy(true);
    setError("");
    setMessage("");
    try {
      const res = await fetch("/auth/resend_otp", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ email }),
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
      title={
        step === "otp"
          ? "Verify your email (OTP)"
          : step === "pending"
            ? "Awaiting approval"
            : "Create your account"
      }
      subtitle={
        <>
          Already have an account?{" "}
          <Link className="text-n-brand hover:underline" to="/login">
            Sign in
          </Link>
        </>
      }
    >
      {step === "register" && (
        <form onSubmit={submit} className="space-y-4">
          <label className="block space-y-1.5">
            <span className="text-sm font-medium text-n-slate-12">Full name</span>
            <input name="user_full_name" required autoFocus placeholder="Jane Doe" className={inputCls} />
          </label>
          <label className="block space-y-1.5">
            <span className="text-sm font-medium text-n-slate-12">Company / Account name</span>
            <input name="account_name" required placeholder="Acme Inc" className={inputCls} />
          </label>
          <label className="block space-y-1.5">
            <span className="text-sm font-medium text-n-slate-12">Work email</span>
            <input name="email" type="email" autoComplete="email" required placeholder="you@company.com" className={inputCls} />
          </label>
          <label className="block space-y-1.5">
            <span className="text-sm font-medium text-n-slate-12">Password</span>
            <input name="password" type="password" minLength={6} required placeholder="At least 6 characters (Aa1!)" className={inputCls} />
          </label>
          <label className="block space-y-1.5">
            <span className="text-sm font-medium text-n-slate-12">Confirm password</span>
            <input name="password_confirmation" type="password" minLength={6} required placeholder="Repeat password" className={inputCls} />
          </label>
          {error && <p role="alert" className="text-sm text-n-ruby-11">{error}</p>}
          <button
            type="submit"
            disabled={busy}
            className="mt-2 flex h-10 w-full items-center justify-center rounded-lg bg-n-brand px-4 text-sm font-medium text-accent-ink transition hover:bg-n-blue-10 disabled:opacity-50"
          >
            {busy ? "Creating account..." : "Create account"}
          </button>
        </form>
      )}

      {step === "otp" && (
        <form onSubmit={verifyOtp} className="space-y-4">
          <div className="flex items-center gap-2 text-sm font-medium text-n-slate-12">
            <MailCheck className="size-5 text-n-brand" />
            <span>Masukkan kode OTP 6 digit untuk {email}</span>
          </div>
          <label className="block space-y-1.5">
            <span className="text-sm font-medium text-n-slate-12">6-digit OTP code</span>
            <input
              required
              autoFocus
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
      )}

      {step === "pending" && (
        <div className="space-y-4 text-sm">
          <div className="flex items-start gap-3 rounded-xl border border-n-weak bg-n-alpha-1 p-4">
            <Clock className="mt-0.5 size-5 shrink-0 text-amber-500" />
            <div className="space-y-1">
              <div className="font-medium text-n-slate-12">Email verified · Waiting for SuperAdmin</div>
              <p className="text-n-slate-11">
                {message || "Email berhasil diverifikasi. Akun kamu masuk daftar pending dan menunggu persetujuan SuperAdmin."}
              </p>
            </div>
          </div>
          <Link
            to="/login"
            className="flex h-10 w-full items-center justify-center rounded-lg bg-n-brand px-4 text-sm font-medium text-accent-ink transition hover:bg-n-blue-10"
          >
            Back to Sign in
          </Link>
        </div>
      )}
    </AuthShell>
  );
}
