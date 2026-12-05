import { useEffect, useMemo, useState } from "react";
import { Link, useSearchParams } from "react-router";
import { Calendar, Check, Copy, Download, Settings, Share2, X } from "lucide-react";
import { WebsiteFavicon } from "~/components/WebsiteFavicon";
import { apiFetch, getToken } from "~/lib/api";
import { DATE_PRESETS, dateRangeToParams, type DatePreset } from "~/lib/format";

export interface WebsiteInfo {
  id: string;
  name: string;
  domain?: string;
  shareId?: string;
  recorderEnabled?: boolean;
  replayConfig?: Record<string, unknown>;
}

export function useWebsiteContext(websiteId: string | undefined) {
  const [searchParams, setSearchParams] = useSearchParams();
  const preset = (DATE_PRESETS.some((p) => p.value === searchParams.get("range"))
    ? searchParams.get("range")
    : "30d") as DatePreset;

  const setPreset = (next: DatePreset) => {
    const sp = new URLSearchParams(searchParams);
    sp.set("range", next);
    setSearchParams(sp);
  };

  const [website, setWebsite] = useState<WebsiteInfo | null>(null);
  const [activeVisitors, setActiveVisitors] = useState<number>(0);

  useEffect(() => {
    if (!websiteId) return;
    let alive = true;
    void apiFetch<WebsiteInfo>(`/api/websites/${websiteId}`)
      .then((w) => alive && setWebsite(w))
      .catch(() => {});
    void apiFetch<{ visitors: number }>(`/api/websites/${websiteId}/active`)
      .then((a) => alive && setActiveVisitors(a.visitors ?? 0))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [websiteId]);

  const range = useMemo(() => dateRangeToParams(preset), [preset]);
  return { website, activeVisitors, preset, setPreset, range };
}

export function WebsiteHeader({
  websiteId,
  website,
  activeVisitors,
  preset,
  onPresetChange,
  subtitle,
  readOnly,
}: {
  websiteId: string;
  website: WebsiteInfo | null;
  activeVisitors?: number;
  preset: DatePreset;
  onPresetChange: (next: DatePreset) => void;
  subtitle?: string;
  readOnly?: boolean;
}) {
  const [showShare, setShowShare] = useState(false);
  const [copied, setCopied] = useState(false);

  const shareUrl =
    website?.shareId && typeof window !== "undefined"
      ? `${window.location.origin}/apps/venus/share/${website.shareId}`
      : null;

  async function handleExport() {
    try {
      const token = getToken();
      const range = useMemo(() => dateRangeToParams(preset), [preset]);
      const q = new URLSearchParams({
        startAt: String(range.startAt),
        endAt: String(range.endAt),
        unit: range.unit,
        timezone: range.timezone,
      });
      const res = await fetch(`/apps/venus/api/websites/${websiteId}/export?${q}`, {
        headers: token ? { Authorization: `Bearer ${token}` } : {},
      });
      const json = (await res.json()) as { zip?: string };
      if (!json.zip) return;
      const bytes = Uint8Array.from(atob(json.zip), (c) => c.charCodeAt(0));
      const blob = new Blob([bytes], { type: "application/zip" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `${website?.domain || websiteId}-export.zip`;
      a.click();
      URL.revokeObjectURL(url);
    } catch {
      // ignore
    }
  }

  return (
    <>
      <div className="mb-5 flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border-subtle)] pb-4">
        <div className="flex items-center gap-3">
          <div className="flex h-10 w-10 items-center justify-center rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-card)] text-[var(--accent)]">
            <WebsiteFavicon websiteId={websiteId} domain={website?.domain} size="lg" />
          </div>
          <div>
            <div className="flex items-center gap-2.5">
              <h1 className="text-xl font-bold tracking-tight text-[var(--ink-primary)]">
                {website?.name || "Loading..."}
              </h1>
              {subtitle && (
                <span className="rounded-md bg-[var(--bg-muted)] px-2 py-0.5 text-xs font-medium text-[var(--ink-secondary)]">
                  {subtitle}
                </span>
              )}
              {typeof activeVisitors === "number" && (
                <Link
                  to={readOnly ? "#" : `/websites/${websiteId}/realtime`}
                  className="inline-flex items-center gap-1.5 rounded-full border border-[var(--border-subtle)] bg-[var(--bg-card)] px-2.5 py-0.5 tabular-nums text-xs font-medium text-[var(--ink-secondary)] hover:border-[var(--accent)]"
                >
                  <span className="h-2 w-2 rounded-full bg-emerald-500" />
                  <span>{activeVisitors} current</span>
                </Link>
              )}
            </div>
            {website?.domain && (
              <div className="text-xs text-[var(--ink-muted)]">{website.domain}</div>
            )}
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <div className="flex items-center gap-1.5 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-card)] px-2.5 py-1.5 text-xs">
            <Calendar className="h-3.5 w-3.5 text-[var(--accent)]" />
            <select
              value={preset}
              onChange={(e) => onPresetChange(e.target.value as DatePreset)}
              className="bg-transparent font-medium text-[var(--ink-primary)] outline-none"
            >
              {DATE_PRESETS.map((p) => (
                <option key={p.value} value={p.value}>
                  {p.label}
                </option>
              ))}
            </select>
          </div>

          {!readOnly && (
            <>
              <button
                type="button"
                onClick={() => setShowShare(true)}
                className="inline-flex items-center gap-1.5 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-card)] px-3 py-1.5 text-xs font-medium text-[var(--ink-secondary)] hover:bg-[var(--bg-muted)] hover:text-[var(--ink-primary)]"
              >
                <Share2 className="h-3.5 w-3.5" />
                Share
              </button>
              <button
                type="button"
                onClick={handleExport}
                className="inline-flex items-center gap-1.5 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-card)] px-3 py-1.5 text-xs font-medium text-[var(--ink-secondary)] hover:bg-[var(--bg-muted)] hover:text-[var(--ink-primary)]"
              >
                <Download className="h-3.5 w-3.5" />
                Export
              </button>
              <Link
                to={`/websites/${websiteId}/settings`}
                className="inline-flex items-center rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-card)] p-1.5 text-[var(--ink-secondary)] hover:bg-[var(--bg-muted)] hover:text-[var(--ink-primary)]"
                title="Website settings"
              >
                <Settings className="h-4 w-4" />
              </Link>
            </>
          )}
        </div>
      </div>

      {showShare && (
        <div className="fixed inset-0 z-50 grid place-items-center bg-black/50 p-4">
          <div className="venus-card w-full max-w-md p-5 shadow-xl">
            <div className="flex items-center justify-between">
              <h2 className="text-base font-semibold">Share analytics</h2>
              <button type="button" onClick={() => setShowShare(false)} className="rounded p-1 hover:bg-[var(--bg-muted)]">
                <X className="h-4 w-4" />
              </button>
            </div>
            <p className="mt-2 text-xs text-[var(--ink-secondary)]">
              {shareUrl
                ? "Anyone with this public URL can inspect read-only metrics for this website."
                : "Enable a share slug inside Website Settings to publish a public dashboard link."}
            </p>
            {shareUrl && (
              <div className="mt-3 flex items-center gap-2">
                <input readOnly value={shareUrl} className="venus-input flex-1 px-3 py-2 text-xs" />
                <button
                  type="button"
                  onClick={() => {
                    void navigator.clipboard?.writeText(shareUrl);
                    setCopied(true);
                    setTimeout(() => setCopied(false), 1500);
                  }}
                  className="venus-btn-primary inline-flex items-center gap-1 rounded-lg px-3 py-2 text-xs"
                >
                  {copied ? <Check className="h-3.5 w-3.5" /> : <Copy className="h-3.5 w-3.5" />}
                  {copied ? "Copied" : "Copy"}
                </button>
              </div>
            )}
          </div>
        </div>
      )}
    </>
  );
}
