import { useCallback, useEffect, useState } from "react";
import { Folder, Plus, Tag, Trash2 } from "lucide-react";
import { klyroApi, tagBadgeStyle } from "~/lib/api";
import type { KlyroFolder, KlyroTag, KlyroUtmTemplate } from "~/lib/types";

const TAG_COLORS = ["rose", "emerald", "blue", "amber", "purple", "teal", "stone"];

export default function LibraryPage() {
  const [folders, setFolders] = useState<KlyroFolder[]>([]);
  const [tags, setTags] = useState<KlyroTag[]>([]);
  const [utms, setUtms] = useState<KlyroUtmTemplate[]>([]);

  const [folderName, setFolderName] = useState("");
  const [folderDesc, setFolderDesc] = useState("");
  const [tagName, setTagName] = useState("");
  const [tagColor, setTagColor] = useState("rose");

  const [utmName, setUtmName] = useState("");
  const [utmSource, setUtmSource] = useState("");
  const [utmMedium, setUtmMedium] = useState("");
  const [utmCampaign, setUtmCampaign] = useState("");

  const load = useCallback(async () => {
    const [f, t, u] = await Promise.all([
      klyroApi.listFolders(),
      klyroApi.listTags(),
      klyroApi.listUtmTemplates(),
    ]);
    setFolders(f.items);
    setTags(t.items);
    setUtms(u.items);
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  async function addFolder(e: React.FormEvent) {
    e.preventDefault();
    if (!folderName.trim()) return;
    await klyroApi.createFolder({ name: folderName.trim(), description: folderDesc.trim() });
    setFolderName("");
    setFolderDesc("");
    await load();
  }

  async function addTag(e: React.FormEvent) {
    e.preventDefault();
    if (!tagName.trim()) return;
    await klyroApi.createTag({ name: tagName.trim(), color: tagColor });
    setTagName("");
    await load();
  }

  async function addUtm(e: React.FormEvent) {
    e.preventDefault();
    if (!utmName.trim()) return;
    await klyroApi.createUtmTemplate({
      name: utmName.trim(),
      utm_source: utmSource.trim() || null,
      utm_medium: utmMedium.trim() || null,
      utm_campaign: utmCampaign.trim() || null,
    });
    setUtmName("");
    setUtmSource("");
    setUtmMedium("");
    setUtmCampaign("");
    await load();
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-xl font-semibold tracking-tight">Library</h1>
        <p className="mt-0.5 text-xs text-[var(--ink-muted)]">
          Organize links with folders, color-coded tags, and reusable UTM presets
        </p>
      </div>

      <div className="grid grid-cols-1 gap-5 lg:grid-cols-2">
        <section className="klyro-card space-y-4 p-5">
          <h2 className="flex items-center gap-2 text-sm font-medium">
            <Folder size={15} strokeWidth={1.75} className="text-[var(--ink-muted)]" />
            Folders
          </h2>
          <form onSubmit={addFolder} className="flex gap-2">
            <input
              type="text"
              value={folderName}
              onChange={(e) => setFolderName(e.target.value)}
              placeholder="Folder name"
              className="klyro-input h-9 flex-1 px-3 text-xs"
            />
            <input
              type="text"
              value={folderDesc}
              onChange={(e) => setFolderDesc(e.target.value)}
              placeholder="Description"
              className="klyro-input hidden h-9 flex-1 px-3 text-xs sm:block"
            />
            <button
              type="submit"
              className="klyro-btn-primary inline-flex h-9 items-center gap-1 px-3 text-xs"
            >
              <Plus size={14} strokeWidth={2} />
              Add
            </button>
          </form>
          <div className="divide-y divide-[var(--border-subtle)]">
            {folders.length === 0 ? (
              <p className="py-5 text-center text-xs text-[var(--ink-muted)]">No folders yet</p>
            ) : (
              folders.map((f) => (
                <div key={f.id} className="flex items-center justify-between py-2.5 text-xs">
                  <div>
                    <div className="font-medium">{f.name}</div>
                    {f.description && (
                      <div className="text-[11px] text-[var(--ink-muted)]">{f.description}</div>
                    )}
                  </div>
                  <div className="flex items-center gap-2">
                    <span className="tabular-nums text-[var(--ink-muted)]">
                      {f.link_count ?? 0} links
                    </span>
                    <button
                      type="button"
                      onClick={() => klyroApi.deleteFolder(f.id).then(load)}
                      className="rounded p-1 text-[var(--ink-muted)] hover:bg-[var(--negative-soft)] hover:text-[var(--negative)]"
                    >
                      <Trash2 size={13} strokeWidth={1.75} />
                    </button>
                  </div>
                </div>
              ))
            )}
          </div>
        </section>

        <section className="klyro-card space-y-4 p-5">
          <h2 className="flex items-center gap-2 text-sm font-medium">
            <Tag size={15} strokeWidth={1.75} className="text-[var(--ink-muted)]" />
            Tags
          </h2>
          <form onSubmit={addTag} className="flex gap-2">
            <input
              type="text"
              value={tagName}
              onChange={(e) => setTagName(e.target.value)}
              placeholder="Tag name"
              className="klyro-input h-9 flex-1 px-3 text-xs"
            />
            <select
              value={tagColor}
              onChange={(e) => setTagColor(e.target.value)}
              className="klyro-input h-9 px-2.5 text-xs"
            >
              {TAG_COLORS.map((c) => (
                <option key={c} value={c}>
                  {c}
                </option>
              ))}
            </select>
            <button
              type="submit"
              className="klyro-btn-primary inline-flex h-9 items-center gap-1 px-3 text-xs"
            >
              <Plus size={14} strokeWidth={2} />
              Add
            </button>
          </form>
          <div className="flex flex-wrap gap-2">
            {tags.length === 0 ? (
              <p className="w-full py-5 text-center text-xs text-[var(--ink-muted)]">No tags yet</p>
            ) : (
              tags.map((t) => (
                <div
                  key={t.id}
                  className={`inline-flex items-center gap-1.5 rounded-full border px-3 py-1 text-xs ${tagBadgeStyle(
                    t.color,
                  )}`}
                >
                  <span>{t.name}</span>
                  <span className="opacity-70 tabular-nums">({t.link_count ?? 0})</span>
                  <button
                    type="button"
                    onClick={() => klyroApi.deleteTag(t.id).then(load)}
                    className="ml-0.5 hover:opacity-70"
                  >
                    <Trash2 size={11} strokeWidth={1.75} />
                  </button>
                </div>
              ))
            )}
          </div>
        </section>
      </div>

      <section className="klyro-card space-y-4 p-5">
        <h2 className="text-sm font-medium">UTM Templates</h2>
        <form onSubmit={addUtm} className="grid grid-cols-1 gap-2 sm:grid-cols-5">
          <input
            type="text"
            value={utmName}
            onChange={(e) => setUtmName(e.target.value)}
            placeholder="Preset name"
            className="klyro-input h-9 px-3 text-xs"
          />
          <input
            type="text"
            value={utmSource}
            onChange={(e) => setUtmSource(e.target.value)}
            placeholder="utm_source"
            className="klyro-input h-9 px-3 text-xs"
          />
          <input
            type="text"
            value={utmMedium}
            onChange={(e) => setUtmMedium(e.target.value)}
            placeholder="utm_medium"
            className="klyro-input h-9 px-3 text-xs"
          />
          <input
            type="text"
            value={utmCampaign}
            onChange={(e) => setUtmCampaign(e.target.value)}
            placeholder="utm_campaign"
            className="klyro-input h-9 px-3 text-xs"
          />
          <button
            type="submit"
            className="klyro-btn-primary inline-flex h-9 items-center justify-center gap-1 px-3 text-xs"
          >
            <Plus size={14} strokeWidth={2} />
            Save Preset
          </button>
        </form>
        <div className="divide-y divide-[var(--border-subtle)]">
          {utms.length === 0 ? (
            <p className="py-5 text-center text-xs text-[var(--ink-muted)]">
              No UTM templates saved
            </p>
          ) : (
            utms.map((u) => (
              <div key={u.id} className="flex items-center justify-between py-2.5 text-xs">
                <div className="space-x-3">
                  <span className="font-medium">{u.name}</span>
                  <span className="font-mono text-[11px] text-[var(--ink-muted)]">
                    {[
                      u.utm_source && `source=${u.utm_source}`,
                      u.utm_medium && `medium=${u.utm_medium}`,
                      u.utm_campaign && `campaign=${u.utm_campaign}`,
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </span>
                </div>
                <button
                  type="button"
                  onClick={() => klyroApi.deleteUtmTemplate(u.id).then(load)}
                  className="rounded p-1 text-[var(--ink-muted)] hover:bg-[var(--negative-soft)] hover:text-[var(--negative)]"
                >
                  <Trash2 size={13} strokeWidth={1.75} />
                </button>
              </div>
            ))
          )}
        </div>
      </section>
    </div>
  );
}
