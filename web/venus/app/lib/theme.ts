export type ThemeMode = "light" | "dark";
export type OrbitThemeMode = "light" | "dark" | "auto";
export type OrbitRadius = "sm" | "md" | "lg";

export interface VenusThemeConfig {
  preset: string;
  mode: OrbitThemeMode;
  primary: string;
  surface: string;
  radius: OrbitRadius;
}

export interface VenusThemePreset {
  id: string;
  label: string;
  primary: string;
  surface: string;
}

const LEGACY_MODE_KEY = "venus.theme";
const ORBIT_THEME_KEY = "orbit.theme.v2.venus";
const API_URL = "/api/v1/orbit/theme?app=venus";

export const VENUS_THEME_PRESETS: VenusThemePreset[] = [
  { id: "venus-gold", label: "Venus Gold", primary: "#C89228", surface: "" },
  { id: "orbit-jade", label: "Orbit Jade", primary: "#2E9B78", surface: "" },
  { id: "pulsar-cobalt", label: "Pulsar Cobalt", primary: "#3B7AF5", surface: "" },
  { id: "saturn-terracotta", label: "Saturn Terracotta", primary: "#C96E32", surface: "" },
  { id: "mercury-teal", label: "Mercury Teal", primary: "#17859C", surface: "" },
  { id: "cosmic-violet", label: "Cosmic Violet", primary: "#7C3AED", surface: "" },
  { id: "crimson-rose", label: "Crimson Rose", primary: "#E11D48", surface: "" },
  { id: "graphite", label: "Graphite", primary: "#334155", surface: "" },
];

export const DEFAULT_VENUS_THEME: VenusThemeConfig = {
  preset: "venus-gold",
  mode: "auto",
  primary: "#C89228",
  surface: "",
  radius: "md",
};

export function normalizeHex(raw: string | null | undefined, fallback = ""): string {
  const s = (raw || "").trim().replace(/^#/, "");
  if (/^[0-9a-fA-F]{3}$/.test(s)) {
    return (
      "#" +
      s
        .split("")
        .map((c) => c + c)
        .join("")
        .toUpperCase()
    );
  }
  if (/^[0-9a-fA-F]{6}$/.test(s)) return `#${s.toUpperCase()}`;
  return fallback;
}

function hexToRgb(hex: string): [number, number, number] {
  const n = normalizeHex(hex, "#C89228").slice(1);
  return [
    parseInt(n.slice(0, 2), 16),
    parseInt(n.slice(2, 4), 16),
    parseInt(n.slice(4, 6), 16),
  ];
}

function mixHex(a: string, b: string, ratioB: number): string {
  const [ar, ag, ab] = hexToRgb(a);
  const [br, bg, bb] = hexToRgb(b);
  const k = Math.max(0, Math.min(1, ratioB));
  const toHex = (v: number) => Math.round(v).toString(16).padStart(2, "0");
  return `#${toHex(ar * (1 - k) + br * k)}${toHex(ag * (1 - k) + bg * k)}${toHex(ab * (1 - k) + bb * k)}`.toUpperCase();
}

function sanitizeConfig(raw: Partial<VenusThemeConfig> | null | undefined): VenusThemeConfig {
  const mode: OrbitThemeMode =
    raw?.mode === "dark" || raw?.mode === "light" || raw?.mode === "auto"
      ? raw.mode
      : DEFAULT_VENUS_THEME.mode;
  const radius: OrbitRadius =
    raw?.radius === "sm" || raw?.radius === "md" || raw?.radius === "lg"
      ? raw.radius
      : DEFAULT_VENUS_THEME.radius;
  const primary = normalizeHex(raw?.primary, DEFAULT_VENUS_THEME.primary);
  const surface = normalizeHex(raw?.surface, "");
  const preset =
    typeof raw?.preset === "string" && raw.preset.trim()
      ? raw.preset.trim()
      : DEFAULT_VENUS_THEME.preset;
  return { preset, mode, primary, surface, radius };
}

function resolveMode(raw: string | null | undefined): ThemeMode {
  if (raw === "dark") return "dark";
  if (raw === "light") return "light";
  if (typeof window !== "undefined" && window.matchMedia?.("(prefers-color-scheme: dark)").matches) {
    return "dark";
  }
  return "light";
}

function readStoredConfig(): VenusThemeConfig | null {
  if (typeof window === "undefined") return null;
  try {
    const raw = localStorage.getItem(ORBIT_THEME_KEY);
    if (!raw) return null;
    return sanitizeConfig(JSON.parse(raw) as Partial<VenusThemeConfig>);
  } catch {
    return null;
  }
}

export function getVenusTheme(): VenusThemeConfig {
  return readStoredConfig() || { ...DEFAULT_VENUS_THEME };
}

function applyConfigToDom(cfg: VenusThemeConfig): ThemeMode {
  if (typeof document === "undefined") return "light";
  const root = document.documentElement;
  const effectiveMode = resolveMode(cfg.mode);

  if (effectiveMode === "dark") {
    root.classList.add("dark");
    root.style.colorScheme = "dark";
  } else {
    root.classList.remove("dark");
    root.style.colorScheme = "light";
  }

  root.dataset.orbitRadius = cfg.radius;
  const primary = normalizeHex(cfg.primary, DEFAULT_VENUS_THEME.primary);
  root.style.setProperty("--orbit-loader-accent", primary);

  const [r, g, b] = hexToRgb(primary);
  const luminance = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
  root.style.setProperty("--accent-ink", luminance > 0.3 ? "#14120F" : "#FFFFFF");

  if (primary === DEFAULT_VENUS_THEME.primary) {
    for (const v of [
      "--accent",
      "--accent-hover",
      "--accent-active",
      "--accent-light",
      "--accent-soft",
      "--chart-primary",
      "--chart-secondary",
      "--chart-tertiary",
    ]) {
      root.style.removeProperty(v);
    }
  } else {
    const hover = effectiveMode === "dark" ? mixHex(primary, "#FFFFFF", 0.16) : mixHex(primary, "#000000", 0.14);
    const active = effectiveMode === "dark" ? mixHex(primary, "#FFFFFF", 0.28) : mixHex(primary, "#000000", 0.26);
    const light = mixHex(primary, "#FFFFFF", 0.24);
    const secondary = mixHex(primary, "#FFFFFF", 0.34);
    const tertiary = mixHex(primary, "#000000", 0.32);
    root.style.setProperty("--accent", primary);
    root.style.setProperty("--accent-hover", hover);
    root.style.setProperty("--accent-active", active);
    root.style.setProperty("--accent-light", light);
    root.style.setProperty("--accent-soft", `rgba(${r}, ${g}, ${b}, ${effectiveMode === "dark" ? 0.2 : 0.14})`);
    root.style.setProperty("--chart-primary", primary);
    root.style.setProperty("--chart-secondary", secondary);
    root.style.setProperty("--chart-tertiary", tertiary);
  }

  const surface = normalizeHex(cfg.surface, "");
  if (surface && effectiveMode === "light") {
    root.style.setProperty("--bg-canvas", surface);
  } else {
    root.style.removeProperty("--bg-canvas");
  }

  return effectiveMode;
}

export function setVenusTheme(next: Partial<VenusThemeConfig>): VenusThemeConfig {
  const merged = sanitizeConfig({ ...getVenusTheme(), ...next });
  if (typeof window !== "undefined") {
    try {
      localStorage.setItem(ORBIT_THEME_KEY, JSON.stringify(merged));
    } catch {
      // ignore storage errors
    }
  }
  const effective = applyConfigToDom(merged);
  if (typeof window !== "undefined") {
    localStorage.setItem(LEGACY_MODE_KEY, effective);
  }
  return merged;
}

export async function saveVenusThemeToServer(next: Partial<VenusThemeConfig>): Promise<VenusThemeConfig> {
  const cfg = setVenusTheme(next);
  const res = await fetch(API_URL, {
    method: "PUT",
    credentials: "include",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(cfg),
  });
  if (!res.ok) {
    throw new Error(`HTTP ${res.status}`);
  }
  const saved = sanitizeConfig((await res.json()) as Partial<VenusThemeConfig>);
  return setVenusTheme(saved);
}

export async function resetVenusTheme(): Promise<VenusThemeConfig> {
  try {
    return await saveVenusThemeToServer(DEFAULT_VENUS_THEME);
  } catch {
    return setVenusTheme(DEFAULT_VENUS_THEME);
  }
}

export function getTheme(): ThemeMode {
  if (typeof document === "undefined") return "light";
  return document.documentElement.classList.contains("dark") ? "dark" : "light";
}

export function setTheme(mode: ThemeMode) {
  if (typeof document === "undefined") return;
  setVenusTheme({ mode });
}

export function toggleTheme(): ThemeMode {
  const next: ThemeMode = getTheme() === "dark" ? "light" : "dark";
  setTheme(next);
  void saveVenusThemeToServer({ mode: next }).catch(() => {});
  return next;
}

export function initTheme() {
  if (typeof window === "undefined") return;
  const params = new URLSearchParams(window.location.search);
  const queryTheme = params.get("theme");
  const stored = readStoredConfig();

  if (queryTheme === "dark" || queryTheme === "light") {
    applyConfigToDom(sanitizeConfig({ ...(stored || DEFAULT_VENUS_THEME), mode: queryTheme }));
    localStorage.setItem(LEGACY_MODE_KEY, queryTheme);
    return;
  }

  if (stored) {
    applyConfigToDom(stored);
  } else {
    const legacy = localStorage.getItem(LEGACY_MODE_KEY);
    const initialMode: OrbitThemeMode = legacy === "dark" || legacy === "light" ? legacy : DEFAULT_VENUS_THEME.mode;
    applyConfigToDom({ ...DEFAULT_VENUS_THEME, mode: initialMode });
  }

  void fetch(API_URL, { cache: "no-store", credentials: "include" })
    .then((r) => (r.ok ? r.json() : null))
    .then((srv: Partial<VenusThemeConfig> | null) => {
      if (!srv) return;
      setVenusTheme(srv);
    })
    .catch(() => {});
}
