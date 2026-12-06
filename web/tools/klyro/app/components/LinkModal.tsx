import { useEffect, useState } from "react";
import { Plus, RefreshCw, Sparkles, Trash2, X } from "lucide-react";
import { klyroApi, tagBadgeStyle } from "~/lib/api";
import type {
  KlyroDomain,
  KlyroFolder,
  KlyroLink,
  KlyroTag,
  KlyroUtmTemplate,
  TestVariant,
} from "~/lib/types";

type TabId = "general" | "utm" | "targeting" | "security";

export function LinkModal({
  editing,
  domains,
  folders,
  tags,
  utmTemplates,
  defaultDomain,
  onClose,
  onSaved,
}: {
  editing: KlyroLink | null;
  domains: KlyroDomain[];
  folders: KlyroFolder[];
  tags: KlyroTag[];
  utmTemplates: KlyroUtmTemplate[];
  defaultDomain: string;
  onClose: () => void;
  onSaved: () => void;
}) {
  const [tab, setTab] = useState<TabId>("general");
  const [url, setUrl] = useState(editing?.url ?? "");
  const [domain, setDomain] = useState(editing?.domain ?? defaultDomain);
  const [key, setKey] = useState(editing?.key ?? "");
  const [folderId, setFolderId] = useState(editing?.folder_id ?? "");
  const [selectedTags, setSelectedTags] = useState<string[]>(
    editing?.tags.map((t) => t.id) ?? [],
  );
  const [comments, setComments] = useState(editing?.comments ?? "");
  const [title, setTitle] = useState(editing?.title ?? "");
  const [description, setDescription] = useState(editing?.description ?? "");
  const [image, setImage] = useState(editing?.image ?? "");
  const [proxy, setProxy] = useState(editing?.proxy ?? false);

  const [utmSource, setUtmSource] = useState(editing?.utm_source ?? "");
  const [utmMedium, setUtmMedium] = useState(editing?.utm_medium ?? "");
  const [utmCampaign, setUtmCampaign] = useState(editing?.utm_campaign ?? "");
  const [utmTerm, setUtmTerm] = useState(editing?.utm_term ?? "");
  const [utmContent, setUtmContent] = useState(editing?.utm_content ?? "");
  const [utmRef, setUtmRef] = useState(editing?.utm_ref ?? "");

  const [iosUrl, setIosUrl] = useState(editing?.ios_url ?? "");
  const [androidUrl, setAndroidUrl] = useState(editing?.android_url ?? "");
  const [geoRows, setGeoRows] = useState<Array<{ cc: string; url: string }>>(() =>
    editing?.geo_json
      ? Object.entries(editing.geo_json).map(([cc, u]) => ({ cc, url: u }))
      : [],
  );
  const [variants, setVariants] = useState<TestVariant[]>(
    editing?.test_variants ?? [],
  );

  const [password, setPassword] = useState("");
  const [clearPassword, setClearPassword] = useState(false);
  const [expiresAt, setExpiresAt] = useState(
    editing?.expires_at ? editing.expires_at.slice(0, 16) : "",
  );
  const [expiredUrl, setExpiredUrl] = useState(editing?.expired_url ?? "");
  const [disabled, setDisabled] = useState(editing?.disabled ?? false);
  const [doIndex, setDoIndex] = useState(editing?.do_index ?? false);
  const [publicStats, setPublicStats] = useState(editing?.public_stats ?? false);

  const [keyStatus, setKeyStatus] = useState<"idle" | "available" | "taken">("idle");
  const [fetchingMeta, setFetchingMeta] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    const trimmed = key.trim();
    if (!trimmed || (editing && editing.key === trimmed && editing.domain === domain)) {
      setKeyStatus("idle");
      return;
    }
    const t = setTimeout(() => {
      klyroApi
        .checkExists(domain, trimmed)
        .then((r) => setKeyStatus(r.exists ? "taken" : "available"))
        .catch(() => setKeyStatus("idle"));
    }, 280);
    return () => clearTimeout(t);
  }, [domain, key, editing]);

  function randomizeKey() {
    const alphabet = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let next = "";
    for (let i = 0; i < 7; i++) {
      next += alphabet[Math.floor(Math.random() * alphabet.length)];
    }
    setKey(next);
  }

  async function fetchMeta() {
    if (!url.trim()) return;
    setFetchingMeta(true);
    setError("");
    try {
      const m = await klyroApi.metatags(url.trim());
      if (m.title) setTitle(m.title);
      if (m.description) setDescription(m.description);
      if (m.image) setImage(m.image);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Could not fetch preview");
    } finally {
      setFetchingMeta(false);
    }
  }

  function applyUtmTemplate(tplId: string) {
    const tpl = utmTemplates.find((t) => t.id === tplId);
    if (!tpl) return;
    setUtmSource(tpl.utm_source ?? "");
    setUtmMedium(tpl.utm_medium ?? "");
    setUtmCampaign(tpl.utm_campaign ?? "");
    setUtmTerm(tpl.utm_term ?? "");
    setUtmContent(tpl.utm_content ?? "");
    setUtmRef(tpl.utm_ref ?? "");
  }

  function toggleTag(id: string) {
    setSelectedTags((prev) =>
      prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id],
    );
  }

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    setSaving(true);
    setError("");
    try {
      const geo_json: Record<string, string> = {};
      for (const row of geoRows) {
        const cc = row.cc.trim().toUpperCase();
        const target = row.url.trim();
        if (cc && target) geo_json[cc] = target;
      }
      const cleanVariants = variants.filter((v) => v.url.trim() !== "");

      const payload: Record<string, unknown> = {
        url: url.trim(),
        domain,
        key: key.trim() || undefined,
        title: title.trim() || null,
        description: description.trim() || null,
        image: image.trim() || null,
        proxy,
        do_index: doIndex,
        disabled,
        expires_at: expiresAt ? new Date(expiresAt).toISOString() : null,
        expired_url: expiredUrl.trim() || null,
        ios_url: iosUrl.trim() || null,
        android_url: androidUrl.trim() || null,
        geo_json: Object.keys(geo_json).length ? geo_json : null,
        test_variants: cleanVariants.length ? cleanVariants : null,
        utm_source: utmSource.trim() || null,
        utm_medium: utmMedium.trim() || null,
        utm_campaign: utmCampaign.trim() || null,
        utm_term: utmTerm.trim() || null,
        utm_content: utmContent.trim() || null,
        utm_ref: utmRef.trim() || null,
        comments: comments.trim() || null,
        public_stats: publicStats,
        folder_id: folderId || null,
        tag_ids: selectedTags,
      };
      if (clearPassword) {
        payload.password = null;
      } else if (password.trim()) {
        payload.password = password.trim();
      }

      if (editing) {
        await klyroApi.updateLink(editing.id, payload);
      } else {
        await klyroApi.createLink(payload);
      }
      onSaved();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Failed to save link");
    } finally {
      setSaving(false);
    }
  }

  const tabs: Array<{ id: TabId; label: string }> = [
    { id: "general", label: "General & OG" },
    { id: "utm", label: "UTM Builder" },
    { id: "targeting", label: "Device, Geo & A/B" },
    { id: "security", label: "Password & Expiry" },
  ];

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4">
      <form
        onSubmit={handleSubmit}
        className="klyro-card flex max-h-[90vh] w-full max-w-2xl flex-col overflow-hidden shadow-2xl"
      >
        <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-6 py-4">
          <h2 className="text-base font-semibold">
            {editing ? `Edit ${editing.domain}/${editing.key}` : "Create Short Link"}
          </h2>
          <button
            type="button"
            onClick={onClose}
            className="flex h-8 w-8 items-center justify-center rounded-lg text-[var(--ink-secondary)] hover:bg-[var(--bg-muted)]"
          >
            <X size={16} strokeWidth={1.75} />
          </button>
        </div>

        <div className="flex gap-1 border-b border-[var(--border-subtle)] bg-[var(--bg-muted)]/50 px-6 py-2">
          {tabs.map((t) => (
            <button
              key={t.id}
              type="button"
              onClick={() => setTab(t.id)}
              className={`rounded-md px-3 py-1.5 text-xs font-medium transition-colors ${
                tab === t.id
                  ? "bg-[var(--bg-card)] text-[var(--ink-primary)] shadow-xs"
                  : "text-[var(--ink-secondary)] hover:text-[var(--ink-primary)]"
              }`}
            >
              {t.label}
            </button>
          ))}
        </div>

        <div className="flex-1 space-y-4 overflow-y-auto p-6">
          {error && (
            <div className="rounded-lg bg-[var(--negative-soft)] px-3 py-2 text-xs text-[var(--negative)]">
              {error}
            </div>
          )}

          {tab === "general" && (
            <>
              <div>
                <div className="mb-1 flex items-center justify-between">
                  <label className="text-xs font-medium text-[var(--ink-secondary)]">
                    Destination URL
                  </label>
                  <button
                    type="button"
                    onClick={fetchMeta}
                    disabled={fetchingMeta || !url.trim()}
                    className="inline-flex items-center gap-1 text-xs text-[var(--accent)] hover:underline disabled:opacity-40"
                  >
                    <Sparkles size={12} strokeWidth={1.75} />
                    {fetchingMeta ? "Fetching..." : "Fetch preview"}
                  </button>
                </div>
                <input
                  type="text"
                  required
                  value={url}
                  onChange={(e) => setUrl(e.target.value)}
                  placeholder="https://circleit.dev/product?launch=2026"
                  className="klyro-input h-10 w-full px-3 text-sm"
                />
              </div>

              <div>
                <label className="mb-1 block text-xs font-medium text-[var(--ink-secondary)]">
                  Short Link
                </label>
                <div className="flex gap-2">
                  <select
                    value={domain}
                    onChange={(e) => setDomain(e.target.value)}
                    className="klyro-input h-10 px-3 font-mono text-xs"
                  >
                    {domains.map((d) => (
                      <option key={d.id} value={d.slug}>
                        {d.slug}
                      </option>
                    ))}
                  </select>
                  <div className="relative flex-1">
                    <input
                      type="text"
                      value={key}
                      onChange={(e) => setKey(e.target.value)}
                      placeholder="Auto-generated slug (or custom)"
                      className="klyro-input h-10 w-full px-3 pr-9 font-mono text-xs"
                    />
                    <button
                      type="button"
                      onClick={randomizeKey}
                      title="Random slug"
                      className="absolute top-1.5 right-1.5 flex h-7 w-7 items-center justify-center rounded-md text-[var(--ink-secondary)] hover:bg-[var(--bg-muted)]"
                    >
                      <RefreshCw size={13} strokeWidth={1.75} />
                    </button>
                  </div>
                </div>
                {keyStatus === "available" && (
                  <p className="mt-1 text-[11px] text-[var(--positive)]">Slug is available</p>
                )}
                {keyStatus === "taken" && (
                  <p className="mt-1 text-[11px] text-[var(--negative)]">
                    Slug is already taken on {domain}
                  </p>
                )}
              </div>

              <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                <div>
                  <label className="mb-1 block text-xs font-medium text-[var(--ink-secondary)]">
                    Folder
                  </label>
                  <select
                    value={folderId}
                    onChange={(e) => setFolderId(e.target.value)}
                    className="klyro-input h-9 w-full px-3 text-xs"
                  >
                    <option value="">No folder</option>
                    {folders.map((f) => (
                      <option key={f.id} value={f.id}>
                        {f.name}
                      </option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="mb-1 block text-xs font-medium text-[var(--ink-secondary)]">
                    Internal note
                  </label>
                  <input
                    type="text"
                    value={comments}
                    onChange={(e) => setComments(e.target.value)}
                    placeholder="Campaign context"
                    className="klyro-input h-9 w-full px-3 text-xs"
                  />
                </div>
              </div>

              {tags.length > 0 && (
                <div>
                  <label className="mb-1.5 block text-xs font-medium text-[var(--ink-secondary)]">
                    Tags
                  </label>
                  <div className="flex flex-wrap gap-1.5">
                    {tags.map((t) => {
                      const active = selectedTags.includes(t.id);
                      return (
                        <button
                          key={t.id}
                          type="button"
                          onClick={() => toggleTag(t.id)}
                          className={`rounded-full border px-2.5 py-0.5 text-xs transition-opacity ${tagBadgeStyle(
                            t.color,
                          )} ${active ? "opacity-100 ring-1 ring-current" : "opacity-55 hover:opacity-90"}`}
                        >
                          {t.name}
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}

              <div className="space-y-3 rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-muted)]/40 p-4">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-medium">Custom Social Preview (OG Proxy)</span>
                  <label className="flex cursor-pointer items-center gap-2 text-xs text-[var(--ink-secondary)]">
                    <input
                      type="checkbox"
                      checked={proxy}
                      onChange={(e) => setProxy(e.target.checked)}
                      className="h-4 w-4 accent-[var(--accent)]"
                    />
                    Serve custom OG to crawlers
                  </label>
                </div>
                <input
                  type="text"
                  value={title}
                  onChange={(e) => setTitle(e.target.value)}
                  placeholder="Title"
                  className="klyro-input h-9 w-full px-3 text-xs"
                />
                <input
                  type="text"
                  value={description}
                  onChange={(e) => setDescription(e.target.value)}
                  placeholder="Description"
                  className="klyro-input h-9 w-full px-3 text-xs"
                />
                <input
                  type="text"
                  value={image}
                  onChange={(e) => setImage(e.target.value)}
                  placeholder="OG Image URL (https://...)"
                  className="klyro-input h-9 w-full px-3 text-xs"
                />
              </div>
            </>
          )}

          {tab === "utm" && (
            <div className="space-y-3">
              {utmTemplates.length > 0 && (
                <div>
                  <label className="mb-1 block text-xs font-medium text-[var(--ink-secondary)]">
                    Apply saved template
                  </label>
                  <select
                    defaultValue=""
                    onChange={(e) => applyUtmTemplate(e.target.value)}
                    className="klyro-input h-9 w-full px-3 text-xs"
                  >
                    <option value="">Choose UTM template...</option>
                    {utmTemplates.map((t) => (
                      <option key={t.id} value={t.id}>
                        {t.name}
                      </option>
                    ))}
                  </select>
                </div>
              )}
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <Field label="UTM Source" value={utmSource} onChange={setUtmSource} placeholder="google, instagram" />
                <Field label="UTM Medium" value={utmMedium} onChange={setUtmMedium} placeholder="cpc, social, email" />
                <Field label="UTM Campaign" value={utmCampaign} onChange={setUtmCampaign} placeholder="launch_2026" />
                <Field label="UTM Term" value={utmTerm} onChange={setUtmTerm} placeholder="keyword" />
                <Field label="UTM Content" value={utmContent} onChange={setUtmContent} placeholder="banner_top" />
                <Field label="Referral (ref)" value={utmRef} onChange={setUtmRef} placeholder="partner" />
              </div>
            </div>
          )}

          {tab === "targeting" && (
            <div className="space-y-5">
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <Field label="iOS Target URL" value={iosUrl} onChange={setIosUrl} placeholder="https://apps.apple.com/..." />
                <Field label="Android Target URL" value={androidUrl} onChange={setAndroidUrl} placeholder="https://play.google.com/..." />
              </div>

              <div>
                <div className="mb-2 flex items-center justify-between">
                  <span className="text-xs font-medium text-[var(--ink-secondary)]">
                    Geo Targeting (ISO-2 Country Code via Veyra GeoIP)
                  </span>
                  <button
                    type="button"
                    onClick={() => setGeoRows((r) => [...r, { cc: "ID", url: "" }])}
                    className="inline-flex items-center gap-1 text-xs text-[var(--accent)] hover:underline"
                  >
                    <Plus size={12} strokeWidth={1.75} />
                    Add country rule
                  </button>
                </div>
                <div className="space-y-2">
                  {geoRows.map((row, idx) => (
                    <div key={idx} className="flex items-center gap-2">
                      <input
                        type="text"
                        maxLength={2}
                        value={row.cc}
                        onChange={(e) =>
                          setGeoRows((prev) =>
                            prev.map((item, i) =>
                              i === idx ? { ...item, cc: e.target.value.toUpperCase() } : item,
                            ),
                          )
                        }
                        placeholder="ID"
                        className="klyro-input h-9 w-16 px-2 text-center font-mono text-xs uppercase"
                      />
                      <input
                        type="text"
                        value={row.url}
                        onChange={(e) =>
                          setGeoRows((prev) =>
                            prev.map((item, i) => (i === idx ? { ...item, url: e.target.value } : item)),
                          )
                        }
                        placeholder="https://id.circleit.dev"
                        className="klyro-input h-9 flex-1 px-3 text-xs"
                      />
                      <button
                        type="button"
                        onClick={() => setGeoRows((prev) => prev.filter((_, i) => i !== idx))}
                        className="flex h-9 w-9 items-center justify-center rounded-lg text-[var(--ink-muted)] hover:bg-[var(--bg-muted)]"
                      >
                        <Trash2 size={14} strokeWidth={1.75} />
                      </button>
                    </div>
                  ))}
                </div>
              </div>

              <div>
                <div className="mb-2 flex items-center justify-between">
                  <span className="text-xs font-medium text-[var(--ink-secondary)]">
                    A/B Split Testing (2 to 4 variants)
                  </span>
                  {variants.length < 4 && (
                    <button
                      type="button"
                      onClick={() =>
                        setVariants((v) =>
                          v.length === 0
                            ? [
                                { url: url || "", percentage: 50 },
                                { url: "", percentage: 50 },
                              ]
                            : [...v, { url: "", percentage: 25 }],
                        )
                      }
                      className="inline-flex items-center gap-1 text-xs text-[var(--accent)] hover:underline"
                    >
                      <Plus size={12} strokeWidth={1.75} />
                      Add variant
                    </button>
                  )}
                </div>
                <div className="space-y-2">
                  {variants.map((v, idx) => (
                    <div key={idx} className="flex items-center gap-2">
                      <input
                        type="number"
                        min={1}
                        max={100}
                        value={v.percentage}
                        onChange={(e) =>
                          setVariants((prev) =>
                            prev.map((item, i) =>
                              i === idx ? { ...item, percentage: Number(e.target.value) || 0 } : item,
                            ),
                          )
                        }
                        className="klyro-input h-9 w-20 px-2 font-mono text-xs tabular-nums"
                      />
                      <span className="text-xs text-[var(--ink-muted)]">%</span>
                      <input
                        type="text"
                        value={v.url}
                        onChange={(e) =>
                          setVariants((prev) =>
                            prev.map((item, i) => (i === idx ? { ...item, url: e.target.value } : item)),
                          )
                        }
                        placeholder="https://variant.example.com"
                        className="klyro-input h-9 flex-1 px-3 text-xs"
                      />
                      <button
                        type="button"
                        onClick={() => setVariants((prev) => prev.filter((_, i) => i !== idx))}
                        className="flex h-9 w-9 items-center justify-center rounded-lg text-[var(--ink-muted)] hover:bg-[var(--bg-muted)]"
                      >
                        <Trash2 size={14} strokeWidth={1.75} />
                      </button>
                    </div>
                  ))}
                </div>
              </div>
            </div>
          )}

          {tab === "security" && (
            <div className="space-y-4">
              <div>
                <label className="mb-1 block text-xs font-medium text-[var(--ink-secondary)]">
                  Password protection {editing?.has_password ? "(currently locked)" : ""}
                </label>
                <input
                  type="password"
                  value={password}
                  disabled={clearPassword}
                  onChange={(e) => setPassword(e.target.value)}
                  placeholder={editing?.has_password ? "Leave blank to keep existing" : "Optional password"}
                  className="klyro-input h-9 w-full px-3 text-xs"
                />
                {editing?.has_password && (
                  <label className="mt-1.5 flex items-center gap-2 text-xs text-[var(--ink-secondary)]">
                    <input
                      type="checkbox"
                      checked={clearPassword}
                      onChange={(e) => setClearPassword(e.target.checked)}
                      className="h-4 w-4 accent-[var(--accent)]"
                    />
                    Remove password protection
                  </label>
                )}
              </div>

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div>
                  <label className="mb-1 block text-xs font-medium text-[var(--ink-secondary)]">
                    Expiration date
                  </label>
                  <input
                    type="datetime-local"
                    value={expiresAt}
                    onChange={(e) => setExpiresAt(e.target.value)}
                    className="klyro-input h-9 w-full px-3 text-xs"
                  />
                </div>
                <Field
                  label="Expired redirect URL"
                  value={expiredUrl}
                  onChange={setExpiredUrl}
                  placeholder="https://circleit.dev/ended"
                />
              </div>

              <div className="space-y-2.5 border-t border-[var(--border-subtle)] pt-3">
                <label className="flex cursor-pointer items-center gap-2 text-xs text-[var(--ink-secondary)]">
                  <input
                    type="checkbox"
                    checked={disabled}
                    onChange={(e) => setDisabled(e.target.checked)}
                    className="h-4 w-4 accent-[var(--accent)]"
                  />
                  Disable link temporarily (returns HTTP 410)
                </label>
                <label className="flex cursor-pointer items-center gap-2 text-xs text-[var(--ink-secondary)]">
                  <input
                    type="checkbox"
                    checked={doIndex}
                    onChange={(e) => setDoIndex(e.target.checked)}
                    className="h-4 w-4 accent-[var(--accent)]"
                  />
                  Allow search engine indexing (omit noindex header)
                </label>
                <label className="flex cursor-pointer items-center gap-2 text-xs text-[var(--ink-secondary)]">
                  <input
                    type="checkbox"
                    checked={publicStats}
                    onChange={(e) => setPublicStats(e.target.checked)}
                    className="h-4 w-4 accent-[var(--accent)]"
                  />
                  Expose public click stats API (/tools/klyro/public/stats/{domain}/{key || "slug"})
                </label>
              </div>
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-[var(--border-subtle)] px-6 py-4">
          <button
            type="button"
            onClick={onClose}
            className="klyro-btn-secondary h-9 px-4 text-xs"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={saving || keyStatus === "taken"}
            className="klyro-btn-primary h-9 px-4 text-xs disabled:opacity-50"
          >
            {saving ? "Saving..." : editing ? "Save Changes" : "Create Link"}
          </button>
        </div>
      </form>
    </div>
  );
}

function Field({
  label,
  value,
  onChange,
  placeholder,
}: {
  label: string;
  value: string;
  onChange: (v: string) => void;
  placeholder?: string;
}) {
  return (
    <div>
      <label className="mb-1 block text-xs font-medium text-[var(--ink-secondary)]">{label}</label>
      <input
        type="text"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder={placeholder}
        className="klyro-input h-9 w-full px-3 text-xs"
      />
    </div>
  );
}
