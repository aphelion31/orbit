export type DatePreset = "24h" | "7d" | "30d" | "90d";

export const DATE_PRESETS: { value: DatePreset; label: string }[] = [
  { value: "24h", label: "Last 24 hours" },
  { value: "7d", label: "Last 7 days" },
  { value: "30d", label: "Last 30 days" },
  { value: "90d", label: "Last 90 days" },
];

export function dateRangeToParams(preset: DatePreset): {
  startAt: number;
  endAt: number;
  unit: "hour" | "day";
  timezone: string;
} {
  const endAt = Date.now();
  const hours =
    preset === "24h" ? 24 : preset === "7d" ? 24 * 7 : preset === "30d" ? 24 * 30 : 24 * 90;
  const startAt = endAt - hours * 3600 * 1000;
  const unit = preset === "24h" ? "hour" : "day";
  const timezone = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  return { startAt, endAt, unit, timezone };
}

export function formatCompact(n: number | undefined | null): string {
  const v = Number(n ?? 0);
  if (!Number.isFinite(v)) return "0";
  const abs = Math.abs(v);
  if (abs >= 1_000_000) return `${(v / 1_000_000).toFixed(1).replace(/\.0$/, "")}m`;
  if (abs >= 10_000) return `${(v / 1_000).toFixed(1).replace(/\.0$/, "")}k`;
  if (abs >= 1_000) return v.toLocaleString("en-US");
  return String(Math.round(v));
}

export function formatDuration(seconds: number | undefined | null): string {
  const s = Math.max(0, Math.round(Number(seconds ?? 0)));
  if (!Number.isFinite(s) || s === 0) return "0s";
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const rem = s % 60;
  if (h > 0) return `${h}h ${m}m`;
  if (m > 0) return `${m}m ${rem}s`;
  return `${rem}s`;
}

export function formatPercent(n: number | undefined | null): string {
  const v = Number(n ?? 0);
  if (!Number.isFinite(v)) return "0%";
  return `${Math.round(v)}%`;
}

export function formatMoney(n: number | undefined | null, currency = "USD"): string {
  const v = Number(n ?? 0);
  if (!Number.isFinite(v)) return "$0";
  try {
    return new Intl.NumberFormat("en-US", {
      style: "currency",
      currency: currency.toUpperCase(),
      maximumFractionDigits: v >= 100 ? 0 : 2,
    }).format(v);
  } catch {
    return `$${v.toFixed(2)}`;
  }
}

export function formatShortDate(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleDateString("en-US", { month: "short", day: "numeric" });
}

export function formatDateTime(iso: string | undefined | null): string {
  if (!iso) return "—";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString("en-US", {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

const regionNames =
  typeof Intl !== "undefined" && typeof Intl.DisplayNames === "function"
    ? new Intl.DisplayNames(["en"], { type: "region" })
    : null;

export function countryLabel(code: string | undefined | null): string {
  if (!code) return "Unknown";
  const upper = code.trim().toUpperCase();
  if (upper.length !== 2) return code;
  const flag = String.fromCodePoint(...[...upper].map((c) => 127397 + c.charCodeAt(0)));
  let name = upper;
  try {
    name = regionNames?.of(upper) || upper;
  } catch {
    name = upper;
  }
  return `${flag} ${name}`;
}
