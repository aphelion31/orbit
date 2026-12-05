import { useEffect, useState, type FormEvent } from "react";
import { useNavigate } from "react-router";
import { Lock, Moon, Sun } from "lucide-react";
import { useAuth } from "~/lib/auth";
import { getTheme, toggleTheme, type ThemeMode } from "~/lib/theme";

export default function LoginRoute() {
  const { user, login, verifyTwoFactor } = useAuth();
  const navigate = useNavigate();
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [tempToken, setTempToken] = useState<string | null>(null);
  const [code, setCode] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [theme, setThemeState] = useState<ThemeMode>("light");

  useEffect(() => {
    setThemeState(getTheme());
  }, []);

  useEffect(() => {
    if (user) {
      navigate("/dashboard", { replace: true });
    }
  }, [user, navigate]);

  async function onSubmit(e: FormEvent) {
    e.preventDefault();
    setError(null);
    setSubmitting(true);
    try {
      if (tempToken) {
        await verifyTwoFactor(tempToken, code);
        navigate("/dashboard", { replace: true });
      } else {
        const res = await login(username, password);
        if (res.requiresTwoFactor && res.tempToken) {
          setTempToken(res.tempToken);
        } else {
          navigate("/dashboard", { replace: true });
        }
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : "Invalid username or password");
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div className="relative flex min-h-dvh flex-col items-center justify-center bg-[var(--bg-canvas)] px-4">
      <button
        type="button"
        onClick={() => setThemeState(toggleTheme())}
        className="absolute top-4 right-4 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-card)] p-2 text-[var(--ink-secondary)] hover:bg-[var(--bg-muted)]"
        title="Toggle theme"
      >
        {theme === "dark" ? <Sun className="h-4 w-4 text-[var(--accent)]" /> : <Moon className="h-4 w-4" />}
      </button>

      <div className="venus-card w-full max-w-[380px] p-8 shadow-sm">
        <div className="mb-6 flex flex-col items-center text-center">
          <img
            src="/apps/venus/apps/venus-mark.svg"
            alt="Venus"
            className="h-14 w-14 rounded-2xl border border-[var(--border-subtle)] shadow-xs"
          />
          <h1 className="mt-4 text-2xl font-bold tracking-tight text-[var(--ink-primary)]">venus</h1>
          <p className="mt-1 text-xs text-[var(--ink-muted)]">
            {tempToken ? "Enter your two-factor verification code" : "Sign in to your analytics workspace"}
          </p>
        </div>

        {error && (
          <div className="mb-4 rounded-lg border border-[var(--negative)]/30 bg-[var(--negative-soft)] px-3 py-2 text-xs font-medium text-[var(--negative)]">
            {error}
          </div>
        )}

        <form onSubmit={onSubmit} className="space-y-4">
          {!tempToken ? (
            <>
              <div>
                <label className="mb-1.5 block text-xs font-semibold text-[var(--ink-secondary)]">
                  Username
                </label>
                <input
                  type="text"
                  autoComplete="username"
                  required
                  value={username}
                  onChange={(e) => setUsername(e.target.value)}
                  placeholder="admin"
                  className="venus-input w-full px-3 py-2 text-sm"
                />
              </div>
              <div>
                <label className="mb-1.5 block text-xs font-semibold text-[var(--ink-secondary)]">
                  Password
                </label>
                <input
                  type="password"
                  autoComplete="current-password"
                  required
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                  placeholder="••••••••"
                  className="venus-input w-full px-3 py-2 text-sm"
                />
              </div>
            </>
          ) : (
            <div>
              <label className="mb-1.5 flex items-center gap-1.5 text-xs font-semibold text-[var(--ink-secondary)]">
                <Lock className="h-3.5 w-3.5 text-[var(--accent)]" />
                Authenticator code
              </label>
              <input
                type="text"
                inputMode="numeric"
                autoFocus
                required
                value={code}
                onChange={(e) => setCode(e.target.value)}
                placeholder="123456"
                className="venus-input w-full px-3 py-2 text-center font-mono text-base tracking-widest"
              />
            </div>
          )}

          <button
            type="submit"
            disabled={submitting}
            className="venus-btn-primary w-full rounded-lg py-2.5 text-sm disabled:opacity-60"
          >
            {submitting ? "Signing in..." : tempToken ? "Verify" : "Login"}
          </button>
        </form>
      </div>
    </div>
  );
}
