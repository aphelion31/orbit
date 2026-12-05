import { useEffect, useState, type FormEvent } from "react";
import { useNavigate, useParams } from "react-router";
import { Check, Copy } from "lucide-react";
import { apiFetch } from "~/lib/api";
import type { WebsiteInfo } from "~/components/WebsiteHeader";

export default function WebsiteSettingsRoute() {
  const { websiteId } = useParams();
  const navigate = useNavigate();
  const [name, setName] = useState("");
  const [domain, setDomain] = useState("");
  const [shareId, setShareId] = useState("");
  const [replayEnabled, setReplayEnabled] = useState(false);
  const [savedMsg, setSavedMsg] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    if (!websiteId) return;
    void apiFetch<WebsiteInfo>(`/api/websites/${websiteId}`).then((w) => {
      setName(w.name);
      setDomain(w.domain || "");
      setShareId(w.shareId || "");
      setReplayEnabled(Boolean(w.recorderEnabled));
    });
  }, [websiteId]);

  if (!websiteId) return null;

  const origin = typeof window !== "undefined" ? window.location.origin : "https://analytics.example.com";
  const snippet = `<script defer src="${origin}/apps/venus/script.js" data-website-id="${websiteId}"></script>`;

  async function onSave(e: FormEvent) {
    e.preventDefault();
    await apiFetch(`/api/websites/${websiteId}`, {
      method: "POST",
      body: {
        name,
        domain,
        shareId: shareId.trim() || null,
        replayConfig: { replayEnabled, heatmapEnabled: replayEnabled, sampleRate: 1.0 },
      },
    });
    setSavedMsg("Changes saved");
    setTimeout(() => setSavedMsg(null), 2000);
  }

  async function onReset() {
    if (!window.confirm("Clear all collected events and sessions for this website?")) return;
    await apiFetch(`/api/websites/${websiteId}/reset`, { method: "POST" });
    setSavedMsg("Website data reset");
  }

  async function onDelete() {
    if (!window.confirm(`Permanently delete "${name}"?`)) return;
    await apiFetch(`/api/websites/${websiteId}`, { method: "DELETE" });
    navigate("/websites");
  }

  return (
    <div className="max-w-2xl space-y-5">
      <div>
        <h1 className="text-2xl font-bold tracking-tight">Website Settings</h1>
        <p className="text-xs text-[var(--ink-muted)]">Tracking script, recording options, and public share URL</p>
      </div>

      <div className="venus-card p-5">
        <div className="mb-2 flex items-center justify-between">
          <h2 className="text-sm font-bold">Tracking Code</h2>
          <button
            type="button"
            onClick={() => {
              void navigator.clipboard?.writeText(snippet);
              setCopied(true);
              setTimeout(() => setCopied(false), 1500);
            }}
            className="inline-flex items-center gap-1 text-xs font-semibold text-[var(--accent)]"
          >
            {copied ? <Check className="h-3.5 w-3.5" /> : <Copy className="h-3.5 w-3.5" />}
            {copied ? "Copied" : "Copy snippet"}
          </button>
        </div>
        <pre className="overflow-x-auto rounded-lg bg-[var(--bg-muted)] p-3 font-mono text-xs">{snippet}</pre>
      </div>

      <form onSubmit={onSave} className="venus-card space-y-4 p-5">
        <div>
          <label className="mb-1 block text-xs font-semibold text-[var(--ink-secondary)]">Name</label>
          <input required value={name} onChange={(e) => setName(e.target.value)} className="venus-input w-full px-3 py-2 text-sm" />
        </div>
        <div>
          <label className="mb-1 block text-xs font-semibold text-[var(--ink-secondary)]">Domain</label>
          <input required value={domain} onChange={(e) => setDomain(e.target.value)} className="venus-input w-full px-3 py-2 text-sm" />
        </div>
        <div>
          <label className="mb-1 block text-xs font-semibold text-[var(--ink-secondary)]">Share Slug</label>
          <input value={shareId} onChange={(e) => setShareId(e.target.value)} placeholder="Leave blank to disable public share" className="venus-input w-full px-3 py-2 text-sm" />
        </div>
        <label className="flex items-center gap-2 text-xs font-medium">
          <input type="checkbox" checked={replayEnabled} onChange={(e) => setReplayEnabled(e.target.checked)} />
          Enable session replay & click/scroll heatmaps (`/apps/venus/recorder.js`)
        </label>
        <div className="flex items-center gap-3">
          <button type="submit" className="venus-btn-primary rounded-lg px-4 py-2 text-xs">Save changes</button>
          {savedMsg && <span className="text-xs font-medium text-[var(--positive)]">{savedMsg}</span>}
        </div>
      </form>

      <div className="venus-card flex flex-wrap items-center justify-between gap-3 border-[var(--negative)]/30 p-5">
        <div>
          <div className="text-sm font-bold text-[var(--negative)]">Danger Zone</div>
          <div className="text-xs text-[var(--ink-muted)]">Reset metrics or permanently delete this website.</div>
        </div>
        <div className="flex gap-2">
          <button type="button" onClick={() => void onReset()} className="rounded-lg border border-[var(--border-subtle)] px-3 py-2 text-xs font-semibold">
            Reset data
          </button>
          <button type="button" onClick={() => void onDelete()} className="rounded-lg bg-[var(--negative)] px-3 py-2 text-xs font-semibold text-white">
            Delete website
          </button>
        </div>
      </div>
    </div>
  );
}
