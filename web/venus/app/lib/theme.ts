export type ThemeMode = "light" | "dark";

const KEY = "venus.theme";
const ORBIT_THEME_KEY = "orbit.theme.v1";
const LEGACY_ORBIT_THEME_KEY = "orbit_theme_v1";

function resolveMode(raw: string | null | undefined): ThemeMode {
  if (raw === "dark") return "dark";
  if (raw === "light") return "light";
  if (typeof window !== "undefined" && window.matchMedia?.("(prefers-color-scheme: dark)").matches) {
    return "dark";
  }
  return "light";
}

function readOrbitThemeMode(): ThemeMode | null {
  try {
    const raw = localStorage.getItem(ORBIT_THEME_KEY) || localStorage.getItem(LEGACY_ORBIT_THEME_KEY);
    if (!raw) return null;
    const cfg = JSON.parse(raw) as { mode?: string };
    return resolveMode(cfg?.mode);
  } catch {
    return null;
  }
}

export function getTheme(): ThemeMode {
  if (typeof document === "undefined") return "light";
  return document.documentElement.classList.contains("dark") ? "dark" : "light";
}

export function setTheme(mode: ThemeMode) {
  if (typeof document === "undefined") return;
  localStorage.setItem(KEY, mode);
  try {
    const raw = localStorage.getItem(ORBIT_THEME_KEY) || localStorage.getItem(LEGACY_ORBIT_THEME_KEY);
    const cfg = raw ? (JSON.parse(raw) as Record<string, unknown>) : {};
    cfg.mode = mode;
    localStorage.setItem(ORBIT_THEME_KEY, JSON.stringify(cfg));
  } catch {
    // ignore storage errors
  }
  if (mode === "dark") {
    document.documentElement.classList.add("dark");
    document.documentElement.style.colorScheme = "dark";
  } else {
    document.documentElement.classList.remove("dark");
    document.documentElement.style.colorScheme = "light";
  }
}

export function toggleTheme(): ThemeMode {
  const next: ThemeMode = getTheme() === "dark" ? "light" : "dark";
  setTheme(next);
  return next;
}

export function initTheme() {
  const params = new URLSearchParams(window.location.search);
  const queryTheme = params.get("theme");
  if (queryTheme === "dark" || queryTheme === "light") {
    setTheme(queryTheme);
    return;
  }
  const orbitMode = readOrbitThemeMode();
  if (orbitMode) {
    setTheme(orbitMode);
  } else {
    const saved = localStorage.getItem(KEY);
    setTheme(saved === "dark" ? "dark" : "light");
  }
  void fetch("/api/v1/orbit/theme", { cache: "no-store" })
    .then((r) => (r.ok ? r.json() : null))
    .then((srv: { mode?: string; primary?: string } | null) => {
      if (!srv) return;
      try {
        localStorage.setItem(ORBIT_THEME_KEY, JSON.stringify(srv));
      } catch {
        // ignore
      }
      if (srv.primary && /^#[0-9a-fA-F]{6}$/.test(srv.primary)) {
        document.documentElement.style.setProperty("--orbit-loader-accent", srv.primary);
      }
      if (srv.mode) {
        setTheme(resolveMode(srv.mode));
      }
    })
    .catch(() => {});
}
