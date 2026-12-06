import { useCallback, useEffect, useState } from "react";
import { Link, useOutletContext } from "react-router";
import {
  Archive,
  BarChart2,
  Check,
  Copy,
  Download,
  ExternalLink,
  Folder,
  Globe,
  Lock,
  Pencil,
  Plus,
  QrCode,
  Search,
  Shuffle,
  Trash2,
  Upload,
} from "lucide-react";
import { LinkModal } from "~/components/LinkModal";
import { QrModal } from "~/components/QrModal";
import { klyroApi, tagBadgeStyle } from "~/lib/api";
import type {
  KlyroDomain,
  KlyroFolder,
  KlyroLink,
  KlyroMe,
  KlyroTag,
  KlyroUtmTemplate,
} from "~/lib/types";

export default function LinksPage() {
  const { me } = useOutletContext<{ me: KlyroMe | null }>();
  const [links, setLinks] = useState<KlyroLink[]>([]);
  const [total, setTotal] = useState(0);
  const [page, setPage] = useState(1);
  const [search, setSearch] = useState("");
  const [domainFilter, setDomainFilter] = useState("");
  const [folderFilter, setFolderFilter] = useState("");
  const [tagFilter, setTagFilter] = useState("");
  const [archived, setArchived] = useState(false);
  const [sort, setSort] = useState("created_at");

  const [domains, setDomains] = useState<KlyroDomain[]>([]);
  const [folders, setFolders] = useState<KlyroFolder[]>([]);
  const [tags, setTags] = useState<KlyroTag[]>([]);
  const [utmTemplates, setUtmTemplates] = useState<KlyroUtmTemplate[]>([]);

  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [loading, setLoading] = useState(true);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [editing, setEditing] = useState<KlyroLink | null | undefined>(undefined);
  const [qrTarget, setQrTarget] = useState<string | null>(null);
  const [importOpen, setImportOpen] = useState(false);
  const [importText, setImportText] = useState("");
  const [importing, setImporting] = useState(false);
  const [error, setError] = useState("");

  const loadMeta = useCallback(async () => {
    try {
      const [d, f, t, u] = await Promise.all([
        klyroApi.listDomains(),
        klyroApi.listFolders(),
        klyroApi.listTags(),
        klyroApi.listUtmTemplates(),
      ]);
      setDomains(d.items);
      setFolders(f.items);
      setTags(t.items);
      setUtmTemplates(u.items);
    } catch {
      // handled on link fetch
    }
  }, []);

  const loadLinks = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      const res = await klyroApi.listLinks({
        search: search.trim() || undefined,
        domain: domainFilter || undefined,
        folder_id: folderFilter || undefined,
        tag_id: tagFilter || undefined,
        archived,
        sort,
        page,
        per_page: 25,
      });
      setLinks(res.items);
      setTotal(res.total);
      setSelectedIds([]);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Failed to load links");
    } finally {
      setLoading(false);
    }
  }, [search, domainFilter, folderFilter, tagFilter, archived, sort, page]);

  useEffect(() => {
    loadMeta();
  }, [loadMeta]);

  useEffect(() => {
    const t = setTimeout(loadLinks, 120);
    return () => clearTimeout(t);
  }, [loadLinks]);

  function copyShortLink(link: KlyroLink) {
    navigator.clipboard.writeText(link.short_link).catch(() => {});
    setCopiedId(link.id);
    setTimeout(() => setCopiedId((prev) => (prev === link.id ? null : prev)), 1600);
  }

  async function handleBulk(action: string, extra?: { folder_id?: string; tag_id?: string }) {
    if (!selectedIds.length) return;
    await klyroApi.bulkAction({ ids: selectedIds, action, ...extra });
    await loadLinks();
  }

  async function handleDelete(link: KlyroLink) {
    if (!window.confirm(`Delete ${link.domain}/${link.key}? Click history will also be removed.`)) {
      return;
    }
    await klyroApi.deleteLink(link.id);
    await loadLinks();
  }

  async function handleBulkImport(e: React.FormEvent) {
    e.preventDefault();
    const lines = importText
      .split(/\r?\n/)
      .map((l) => l.trim())
      .filter(Boolean);
    if (!lines.length) return;
    setImporting(true);
    setError("");
    try {
      const payload = lines.map((line) => {
        const [urlPart, keyPart] = line.split(",").map((s) => s.trim());
        return {
          url: urlPart,
          key: keyPart || undefined,
          domain: domainFilter || defaultDomain,
        };
      });
      const res = await klyroApi.bulkCreateLinks(payload);
      if (res.errors.length) {
        setError(
          `Imported ${res.created.length}, failed ${res.errors.length}: ${res.errors[0].error}`,
        );
      }
      setImportOpen(false);
      setImportText("");
      await loadLinks();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Bulk import failed");
    } finally {
      setImporting(false);
    }
  }

  const defaultDomain =
    domains.find((d) => d.is_primary)?.slug ??
    domains[0]?.slug ??
    me?.default_domain ??
    "go.circleit.dev";

  const folderNameById = new Map(folders.map((f) => [f.id, f.name]));

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold tracking-tight">Links</h1>
          <p className="mt-0.5 text-xs text-[var(--ink-muted)]">
            <span className="tabular-nums">{total}</span> {archived ? "archived" : "active"} links
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <a
            href="/tools/klyro/api/v1/links/export"
            className="klyro-btn-secondary inline-flex h-9 items-center gap-1.5 px-3 text-xs"
          >
            <Download size={14} strokeWidth={1.75} />
            Export CSV
          </a>
          <button
            type="button"
            onClick={() => setImportOpen(true)}
            className="klyro-btn-secondary inline-flex h-9 items-center gap-1.5 px-3 text-xs"
          >
            <Upload size={14} strokeWidth={1.75} />
            Bulk Import
          </button>
          <button
            type="button"
            onClick={() => setEditing(null)}
            className="klyro-btn-primary inline-flex h-9 items-center gap-1.5 px-3.5 text-xs"
          >
            <Plus size={15} strokeWidth={2} />
            Create Link
          </button>
        </div>
      </div>

      <div className="klyro-card flex flex-wrap items-center gap-2 p-3">
        <div className="relative min-w-[200px] flex-1">
          <Search
            size={15}
            strokeWidth={1.75}
            className="pointer-events-none absolute top-2.5 left-3 text-[var(--ink-muted)]"
          />
          <input
            type="search"
            value={search}
            onChange={(e) => {
              setPage(1);
              setSearch(e.target.value);
            }}
            placeholder="Search slug, destination URL, or note"
            className="klyro-input h-9 w-full pr-3 pl-9 text-xs"
          />
        </div>

        <select
          value={domainFilter}
          onChange={(e) => {
            setPage(1);
            setDomainFilter(e.target.value);
          }}
          className="klyro-input h-9 px-2.5 text-xs"
        >
          <option value="">All domains</option>
          {domains.map((d) => (
            <option key={d.id} value={d.slug}>
              {d.slug}
            </option>
          ))}
        </select>

        <select
          value={folderFilter}
          onChange={(e) => {
            setPage(1);
            setFolderFilter(e.target.value);
          }}
          className="klyro-input h-9 px-2.5 text-xs"
        >
          <option value="">All folders</option>
          {folders.map((f) => (
            <option key={f.id} value={f.id}>
              {f.name}
            </option>
          ))}
        </select>

        <select
          value={tagFilter}
          onChange={(e) => {
            setPage(1);
            setTagFilter(e.target.value);
          }}
          className="klyro-input h-9 px-2.5 text-xs"
        >
          <option value="">All tags</option>
          {tags.map((t) => (
            <option key={t.id} value={t.id}>
              {t.name}
            </option>
          ))}
        </select>

        <select
          value={sort}
          onChange={(e) => setSort(e.target.value)}
          className="klyro-input h-9 px-2.5 text-xs"
        >
          <option value="created_at">Newest</option>
          <option value="clicks">Most clicks</option>
          <option value="last_clicked">Last clicked</option>
        </select>

        <button
          type="button"
          onClick={() => {
            setPage(1);
            setArchived((a) => !a);
          }}
          className={`inline-flex h-9 items-center gap-1.5 rounded-lg border px-3 text-xs font-medium ${
            archived
              ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]"
              : "border-[var(--border-subtle)] text-[var(--ink-secondary)] hover:bg-[var(--bg-muted)]"
          }`}
        >
          <Archive size={14} strokeWidth={1.75} />
          {archived ? "Archived" : "Active"}
        </button>
      </div>

      {selectedIds.length > 0 && (
        <div className="klyro-card flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 text-xs">
          <span className="font-medium tabular-nums">{selectedIds.length} selected</span>
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => handleBulk(archived ? "unarchive" : "archive")}
              className="klyro-btn-secondary h-8 px-2.5 text-xs"
            >
              {archived ? "Unarchive" : "Archive"}
            </button>
            <button
              type="button"
              onClick={() => handleBulk("delete")}
              className="inline-flex h-8 items-center rounded-lg border border-[var(--negative)]/30 px-2.5 text-xs text-[var(--negative)] hover:bg-[var(--negative-soft)]"
            >
              Delete selected
            </button>
          </div>
        </div>
      )}

      {error && (
        <div className="rounded-lg bg-[var(--negative-soft)] px-4 py-2.5 text-xs text-[var(--negative)]">
          {error}
        </div>
      )}

      <div className="klyro-card divide-y divide-[var(--border-subtle)] overflow-hidden">
        {loading && links.length === 0 ? (
          <div className="p-10 text-center text-xs text-[var(--ink-muted)]">Loading links…</div>
        ) : links.length === 0 ? (
          <div className="p-10 text-center">
            <p className="text-sm font-medium">No links match your filters</p>
            <p className="mt-1 text-xs text-[var(--ink-muted)]">
              Create your first short link on {defaultDomain}
            </p>
            <button
              type="button"
              onClick={() => setEditing(null)}
              className="klyro-btn-primary mt-4 inline-flex h-9 items-center gap-1.5 px-4 text-xs"
            >
              <Plus size={14} strokeWidth={2} />
              Create Link
            </button>
          </div>
        ) : (
          links.map((link) => {
            const checked = selectedIds.includes(link.id);
            const hasGeo = link.geo_json && Object.keys(link.geo_json).length > 0;
            const hasAb = link.test_variants && link.test_variants.length >= 2;
            const folderName = link.folder_id ? folderNameById.get(link.folder_id) : null;
            let host = "";
            try {
              host = new URL(link.url).hostname;
            } catch {
              host = "";
            }

            return (
              <div
                key={link.id}
                className="flex flex-col gap-3 px-4 py-3.5 transition-colors hover:bg-[var(--bg-muted)]/35 sm:flex-row sm:items-center sm:justify-between"
              >
                <div className="flex min-w-0 items-start gap-3">
                  <input
                    type="checkbox"
                    checked={checked}
                    onChange={() =>
                      setSelectedIds((prev) =>
                        checked ? prev.filter((id) => id !== link.id) : [...prev, link.id],
                      )
                    }
                    className="mt-1.5 h-4 w-4 shrink-0 accent-[var(--accent)]"
                  />

                  <div className="flex h-8 w-8 shrink-0 items-center justify-center overflow-hidden rounded-full border border-[var(--border-subtle)] bg-[var(--bg-muted)]">
                    {host ? (
                      <img
                        src={`https://www.google.com/s2/favicons?domain=${encodeURIComponent(host)}&sz=32`}
                        alt=""
                        className="h-4 w-4 rounded-sm"
                        loading="lazy"
                      />
                    ) : (
                      <Globe size={14} strokeWidth={1.75} className="text-[var(--ink-muted)]" />
                    )}
                  </div>

                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <a
                        href={link.short_link}
                        target="_blank"
                        rel="noopener noreferrer"
                        className="truncate font-mono text-[13px] font-semibold text-[var(--ink-primary)] hover:text-[var(--accent)]"
                      >
                        {link.domain}/{link.key === "_root" ? "" : link.key}
                      </a>

                      <button
                        type="button"
                        onClick={() => copyShortLink(link)}
                        title="Copy short link"
                        className="inline-flex h-6 w-6 items-center justify-center rounded-md text-[var(--ink-muted)] hover:bg-[var(--bg-muted)] hover:text-[var(--ink-primary)]"
                      >
                        {copiedId === link.id ? (
                          <Check size={13} strokeWidth={2} className="text-[var(--positive)]" />
                        ) : (
                          <Copy size={13} strokeWidth={1.75} />
                        )}
                      </button>

                      {link.has_password && (
                        <span
                          title="Password protected"
                          className="inline-flex items-center gap-1 rounded border border-[var(--border-subtle)] px-1.5 py-0.5 text-[10px] text-[var(--ink-secondary)]"
                        >
                          <Lock size={10} strokeWidth={1.75} /> Locked
                        </span>
                      )}
                      {hasGeo && (
                        <span
                          title="Geo targeting enabled"
                          className="inline-flex items-center gap-1 rounded border border-[var(--border-subtle)] px-1.5 py-0.5 text-[10px] text-[var(--ink-secondary)]"
                        >
                          <Globe size={10} strokeWidth={1.75} /> Geo
                        </span>
                      )}
                      {hasAb && (
                        <span
                          title="A/B split test"
                          className="inline-flex items-center gap-1 rounded border border-[var(--border-subtle)] px-1.5 py-0.5 text-[10px] text-[var(--ink-secondary)]"
                        >
                          <Shuffle size={10} strokeWidth={1.75} /> A/B
                        </span>
                      )}
                      {link.disabled && (
                        <span className="rounded bg-[var(--negative-soft)] px-1.5 py-0.5 text-[10px] text-[var(--negative)]">
                          Disabled
                        </span>
                      )}
                      {folderName && (
                        <span className="inline-flex items-center gap-1 rounded border border-[var(--border-subtle)] px-1.5 py-0.5 text-[10px] text-[var(--ink-muted)]">
                          <Folder size={10} strokeWidth={1.75} />
                          {folderName}
                        </span>
                      )}
                      {link.tags.map((t) => (
                        <span
                          key={t.id}
                          className={`rounded-full border px-2 py-0.5 text-[10px] ${tagBadgeStyle(t.color)}`}
                        >
                          {t.name}
                        </span>
                      ))}
                    </div>

                    <div className="mt-1 flex items-center gap-2 text-xs text-[var(--ink-muted)]">
                      <a
                        href={link.url}
                        target="_blank"
                        rel="noopener noreferrer"
                        className="inline-flex max-w-xl items-center gap-1 truncate hover:text-[var(--ink-secondary)]"
                      >
                        <ExternalLink size={11} strokeWidth={1.75} className="shrink-0" />
                        <span className="truncate">{link.url}</span>
                      </a>
                    </div>
                  </div>
                </div>

                <div className="flex shrink-0 items-center justify-end gap-1.5">
                  <Link
                    to={`/links/${link.id}`}
                    className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-card)] px-2.5 text-xs font-medium tabular-nums text-[var(--ink-primary)] hover:border-[var(--border-strong)]"
                  >
                    <BarChart2 size={13} strokeWidth={1.75} className="text-[var(--accent)]" />
                    {link.clicks.toLocaleString()} clicks
                  </Link>
                  <button
                    type="button"
                    onClick={() => setQrTarget(link.short_link)}
                    title="QR Code"
                    className="flex h-8 w-8 items-center justify-center rounded-lg border border-[var(--border-subtle)] text-[var(--ink-secondary)] hover:bg-[var(--bg-muted)]"
                  >
                    <QrCode size={14} strokeWidth={1.75} />
                  </button>
                  <button
                    type="button"
                    onClick={() => setEditing(link)}
                    title="Edit link"
                    className="flex h-8 w-8 items-center justify-center rounded-lg border border-[var(--border-subtle)] text-[var(--ink-secondary)] hover:bg-[var(--bg-muted)]"
                  >
                    <Pencil size={14} strokeWidth={1.75} />
                  </button>
                  <button
                    type="button"
                    onClick={() => handleDelete(link)}
                    title="Delete link"
                    className="flex h-8 w-8 items-center justify-center rounded-lg border border-[var(--border-subtle)] text-[var(--ink-muted)] hover:bg-[var(--negative-soft)] hover:text-[var(--negative)]"
                  >
                    <Trash2 size={14} strokeWidth={1.75} />
                  </button>
                </div>
              </div>
            );
          })
        )}
      </div>

      {total > 25 && (
        <div className="flex items-center justify-between text-xs text-[var(--ink-muted)]">
          <span className="tabular-nums">
            Page {page} of {Math.ceil(total / 25)}
          </span>
          <div className="flex gap-2">
            <button
              type="button"
              disabled={page <= 1}
              onClick={() => setPage((p) => p - 1)}
              className="klyro-btn-secondary h-8 px-3 disabled:opacity-40"
            >
              Previous
            </button>
            <button
              type="button"
              disabled={page * 25 >= total}
              onClick={() => setPage((p) => p + 1)}
              className="klyro-btn-secondary h-8 px-3 disabled:opacity-40"
            >
              Next
            </button>
          </div>
        </div>
      )}

      {editing !== undefined && (
        <LinkModal
          editing={editing}
          domains={domains}
          folders={folders}
          tags={tags}
          utmTemplates={utmTemplates}
          defaultDomain={defaultDomain}
          onClose={() => setEditing(undefined)}
          onSaved={() => {
            setEditing(undefined);
            loadLinks();
          }}
        />
      )}

      {qrTarget && <QrModal shortLink={qrTarget} onClose={() => setQrTarget(null)} />}

      {importOpen && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4">
          <form onSubmit={handleBulkImport} className="klyro-card w-full max-w-lg p-6 shadow-xl">
            <h2 className="text-base font-semibold">Bulk Import Links</h2>
            <p className="mt-1 text-xs text-[var(--ink-muted)]">
              Enter one URL per line, optionally followed by comma and custom slug (max 250 lines).
            </p>
            <textarea
              rows={7}
              required
              value={importText}
              onChange={(e) => setImportText(e.target.value)}
              placeholder={"https://circleit.dev/docs, docs\nhttps://circleit.dev/pricing, pricing"}
              className="klyro-input mt-4 w-full p-3 font-mono text-xs"
            />
            <div className="mt-4 flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setImportOpen(false)}
                className="klyro-btn-secondary h-9 px-3.5 text-xs"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={importing}
                className="klyro-btn-primary h-9 px-4 text-xs"
              >
                {importing ? "Importing..." : "Import"}
              </button>
            </div>
          </form>
        </div>
      )}
    </div>
  );
}
