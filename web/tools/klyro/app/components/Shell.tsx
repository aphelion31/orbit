import { useEffect, useState } from "react";
import { NavLink, Outlet, useLocation } from "react-router";
import {
  BarChart3,
  FolderKanban,
  Globe,
  Link2,
  Menu,
  Moon,
  Settings,
  Sun,
  X,
} from "lucide-react";
import { klyroApi } from "~/lib/api";
import type { KlyroMe } from "~/lib/types";

const NAV_ITEMS = [
  { to: "/", label: "Links", icon: Link2, end: true },
  { to: "/analytics", label: "Analytics", icon: BarChart3, end: false },
  { to: "/domains", label: "Domains", icon: Globe, end: false },
  { to: "/library", label: "Library", icon: FolderKanban, end: false },
  { to: "/settings", label: "Settings", icon: Settings, end: false },
];

export default function Shell() {
  const location = useLocation();
  const [me, setMe] = useState<KlyroMe | null>(null);
  const [dark, setDark] = useState(false);
  const [mobileOpen, setMobileOpen] = useState(false);

  useEffect(() => {
    setDark(document.documentElement.classList.contains("dark"));
    klyroApi.me().then(setMe).catch(() => {});
  }, []);

  useEffect(() => {
    setMobileOpen(false);
  }, [location.pathname]);

  function toggleTheme() {
    const nextDark = !dark;
    setDark(nextDark);
    const el = document.documentElement;
    if (nextDark) {
      el.classList.add("dark");
      el.style.colorScheme = "dark";
    } else {
      el.classList.remove("dark");
      el.style.colorScheme = "light";
    }
    localStorage.setItem("klyro.theme", nextDark ? "dark" : "light");
  }

  return (
    <div className="flex min-h-screen bg-[var(--bg-canvas)] text-[var(--ink-primary)]">
      <aside className="hidden w-60 shrink-0 flex-col justify-between border-r border-[var(--border-subtle)] bg-[var(--bg-card)] p-4 md:flex">
        <div>
          <div className="mb-6 flex items-center gap-2.5 px-2 pt-1">
            <img
              src="/api/v1/orbit/tools/klyro-mark.svg"
              alt="Klyro"
              className="h-7 w-7 rounded-md"
            />
            <div className="min-w-0">
              <div className="flex items-center gap-2">
                <span className="text-sm font-semibold tracking-tight">Klyro</span>
                {me?.version && (
                  <span className="font-mono text-[11px] text-[var(--ink-muted)]">
                    v{me.version}
                  </span>
                )}
              </div>
              <p className="truncate text-[11px] text-[var(--ink-muted)]">
                One link. Anywhere.
              </p>
            </div>
          </div>

          <nav className="space-y-1" aria-label="Primary">
            {NAV_ITEMS.map((item) => {
              const Icon = item.icon;
              return (
                <NavLink
                  key={item.to}
                  to={item.to}
                  end={item.end}
                  className={({ isActive }) =>
                    `flex h-9 items-center gap-2.5 rounded-lg px-2.5 text-[13.5px] font-medium transition-colors ${
                      isActive
                        ? "bg-[var(--bg-muted)] text-[var(--ink-primary)]"
                        : "text-[var(--ink-secondary)] hover:bg-[var(--bg-muted)]/60 hover:text-[var(--ink-primary)]"
                    }`
                  }
                >
                  <Icon size={16} strokeWidth={1.75} className="shrink-0" />
                  <span>{item.label}</span>
                </NavLink>
              );
            })}
          </nav>
        </div>

        <div className="space-y-3 border-t border-[var(--border-subtle)] pt-3">
          {me?.default_domain && (
            <div className="rounded-lg bg-[var(--bg-muted)] px-2.5 py-2">
              <div className="text-[11px] text-[var(--ink-muted)]">Primary short domain</div>
              <div className="mt-0.5 truncate font-mono text-xs text-[var(--ink-primary)]">
                {me.default_domain}
              </div>
            </div>
          )}

          <div className="flex items-center justify-between gap-2 px-1">
            <span className="truncate text-xs text-[var(--ink-muted)]">
              {me?.email ?? "SuperAdmin"}
            </span>
            <button
              type="button"
              onClick={toggleTheme}
              aria-label="Toggle theme"
              className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-[var(--border-subtle)] text-[var(--ink-secondary)] transition-colors hover:bg-[var(--bg-muted)]"
            >
              {dark ? <Sun size={15} strokeWidth={1.75} /> : <Moon size={15} strokeWidth={1.75} />}
            </button>
          </div>
        </div>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex h-14 items-center justify-between border-b border-[var(--border-subtle)] bg-[var(--bg-card)] px-4 md:hidden">
          <div className="flex items-center gap-2.5">
            <img
              src="/api/v1/orbit/tools/klyro-mark.svg"
              alt="Klyro"
              className="h-6 w-6 rounded-md"
            />
            <span className="text-sm font-semibold">Klyro</span>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={toggleTheme}
              aria-label="Toggle theme"
              className="flex h-8 w-8 items-center justify-center rounded-lg border border-[var(--border-subtle)] text-[var(--ink-secondary)]"
            >
              {dark ? <Sun size={15} strokeWidth={1.75} /> : <Moon size={15} strokeWidth={1.75} />}
            </button>
            <button
              type="button"
              onClick={() => setMobileOpen((v) => !v)}
              aria-label="Toggle menu"
              className="flex h-8 w-8 items-center justify-center rounded-lg border border-[var(--border-subtle)] text-[var(--ink-secondary)]"
            >
              {mobileOpen ? <X size={16} strokeWidth={1.75} /> : <Menu size={16} strokeWidth={1.75} />}
            </button>
          </div>
        </header>

        {mobileOpen && (
          <div className="border-b border-[var(--border-subtle)] bg-[var(--bg-card)] p-3 md:hidden">
            <nav className="space-y-1">
              {NAV_ITEMS.map((item) => {
                const Icon = item.icon;
                return (
                  <NavLink
                    key={item.to}
                    to={item.to}
                    end={item.end}
                    className={({ isActive }) =>
                      `flex h-9 items-center gap-2.5 rounded-lg px-2.5 text-sm font-medium ${
                        isActive
                          ? "bg-[var(--bg-muted)] text-[var(--ink-primary)]"
                          : "text-[var(--ink-secondary)]"
                      }`
                    }
                  >
                    <Icon size={16} strokeWidth={1.75} />
                    <span>{item.label}</span>
                  </NavLink>
                );
              })}
            </nav>
          </div>
        )}

        <main className="mx-auto w-full max-w-[1440px] flex-1 p-5 md:p-8">
          <Outlet context={{ me }} />
        </main>
      </div>
    </div>
  );
}
