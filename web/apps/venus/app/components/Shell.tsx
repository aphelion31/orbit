import { useEffect, useState } from "react";
import { NavLink, Outlet, useLocation, useNavigate, useParams } from "react-router";
import {
  Activity,
  AlignEndHorizontal,
  ArrowLeft,
  Bug,
  ChartPie,
  Clock,
  Eye,
  Flame,
  FolderKanban,
  Gauge,
  Globe,
  Grid2x2,
  LayoutDashboard,
  LinkIcon,
  LogOut,
  Magnet,
  Moon,
  Network,
  PanelLeft,
  PanelsLeftBottom,
  Route as RouteIcon,
  Settings,
  Shield,
  Sun,
  Tag,
  Target,
  TrendingUp,
  User,
  Users,
  Video,
} from "lucide-react";
import { useAuth } from "~/lib/auth";
import { getTheme, toggleTheme, type ThemeMode } from "~/lib/theme";

interface NavItem {
  id: string;
  label: string;
  to: string;
  end?: boolean;
  icon: React.ReactNode;
}

export default function Shell() {
  const { user, loading, logout } = useAuth();
  const navigate = useNavigate();
  const location = useLocation();
  const { websiteId } = useParams();
  const [collapsed, setCollapsed] = useState(false);
  const [theme, setThemeState] = useState<ThemeMode>("light");

  useEffect(() => {
    setThemeState(getTheme());
  }, []);

  useEffect(() => {
    if (!loading && !user) {
      window.location.assign("/master/auth/login?next=%2Fapps%2Fvenus%2F");
    }
  }, [loading, user]);

  if (loading || !user) {
    return (
      <div className="orbit-loader" role="status" aria-label="Menghubungkan sesi Orbit">
        <div className="orbit-loader-badge">
          <div className="orbit-loader-ring" />
          <img
            src="/apps/venus/apps/venus-mark.svg"
            alt="Venus"
            width={24}
            height={24}
            className="orbit-loader-logo"
          />
        </div>
        <span className="orbit-loader-label">Menghubungkan sesi Orbit…</span>
      </div>
    );
  }

  const qs = location.search;
  const mainLinks: NavItem[] = [
    { id: "dashboard", label: "Dashboard", to: "/dashboard", icon: <PanelsLeftBottom className="h-4 w-4" /> },
    { id: "boards", label: "Boards", to: "/boards", icon: <LayoutDashboard className="h-4 w-4" /> },
    { id: "websites", label: "Websites", to: "/websites", icon: <Globe className="h-4 w-4" /> },
    { id: "links", label: "Links", to: "/links", icon: <LinkIcon className="h-4 w-4" /> },
    { id: "pixels", label: "Pixels", to: "/pixels", icon: <Grid2x2 className="h-4 w-4" /> },
    { id: "teams", label: "Teams", to: "/teams", icon: <Users className="h-4 w-4" /> },
  ];

  const websiteSections: { label: string; items: NavItem[] }[] = websiteId
    ? [
        {
          label: "Traffic",
          items: [
            { id: "overview", label: "Overview", to: `/websites/${websiteId}${qs}`, end: true, icon: <Eye className="h-4 w-4" /> },
            { id: "events", label: "Events", to: `/websites/${websiteId}/events${qs}`, icon: <Activity className="h-4 w-4" /> },
            { id: "sessions", label: "Sessions", to: `/websites/${websiteId}/sessions${qs}`, icon: <User className="h-4 w-4" /> },
            { id: "breakdown", label: "Breakdown", to: `/websites/${websiteId}/breakdown${qs}`, icon: <FolderKanban className="h-4 w-4" /> },
          ],
        },
        {
          label: "Behavior",
          items: [
            { id: "goals", label: "Goals", to: `/websites/${websiteId}/goals${qs}`, icon: <Target className="h-4 w-4" /> },
            { id: "funnels", label: "Funnels", to: `/websites/${websiteId}/funnels${qs}`, icon: <AlignEndHorizontal className="h-4 w-4" /> },
            { id: "journeys", label: "Journeys", to: `/websites/${websiteId}/journeys${qs}`, icon: <RouteIcon className="h-4 w-4" /> },
            { id: "retention", label: "Retention", to: `/websites/${websiteId}/retention${qs}`, icon: <Magnet className="h-4 w-4" /> },
            { id: "replays", label: "Replays", to: `/websites/${websiteId}/replays${qs}`, icon: <Video className="h-4 w-4" /> },
            { id: "heatmaps", label: "Heatmaps", to: `/websites/${websiteId}/heatmaps${qs}`, icon: <Flame className="h-4 w-4" /> },
          ],
        },
        {
          label: "Audience & Growth",
          items: [
            { id: "segments", label: "Segments", to: `/websites/${websiteId}/segments${qs}`, icon: <ChartPie className="h-4 w-4" /> },
            { id: "utm", label: "UTM", to: `/websites/${websiteId}/utm${qs}`, icon: <Tag className="h-4 w-4" /> },
            { id: "revenue", label: "Revenue", to: `/websites/${websiteId}/revenue${qs}`, icon: <TrendingUp className="h-4 w-4" /> },
            { id: "attribution", label: "Attribution", to: `/websites/${websiteId}/attribution${qs}`, icon: <Network className="h-4 w-4" /> },
          ],
        },
        {
          label: "Monitoring",
          items: [
            { id: "realtime", label: "Realtime", to: `/websites/${websiteId}/realtime${qs}`, icon: <Clock className="h-4 w-4" /> },
            { id: "performance", label: "Performance", to: `/websites/${websiteId}/performance${qs}`, icon: <Gauge className="h-4 w-4" /> },
            { id: "errors", label: "Errors", to: `/websites/${websiteId}/errors${qs}`, icon: <Bug className="h-4 w-4" /> },
            { id: "site-settings", label: "Settings", to: `/websites/${websiteId}/settings`, icon: <Settings className="h-4 w-4" /> },
          ],
        },
      ]
    : [];

  const navCls = ({ isActive }: { isActive: boolean }) =>
    `flex items-center gap-2.5 rounded-lg px-2.5 py-2 text-sm transition-colors ${
      isActive
        ? "bg-[var(--accent-soft)] font-semibold text-[var(--ink-primary)]"
        : "text-[var(--ink-secondary)] hover:bg-[var(--bg-muted)] hover:text-[var(--ink-primary)]"
    }`;

  return (
    <div className="flex min-h-dvh bg-[var(--bg-canvas)] text-[var(--ink-primary)]">
      {/* Floating Umami SideNav */}
      <aside
        className={`sticky top-2 m-2 hidden h-[calc(100dvh-16px)] shrink-0 flex-col justify-between rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-card)] p-2.5 shadow-xs transition-all duration-150 lg:flex ${
          collapsed ? "w-[64px]" : "w-[240px]"
        }`}
      >
        <div className="flex min-h-0 flex-1 flex-col">
          <div className={`mb-2 flex items-center ${collapsed ? "justify-center" : "justify-between"} px-1.5 py-1.5`}>
            {!collapsed && (
              <NavLink to="/dashboard" className="flex items-center gap-2.5">
                <img src="/apps/venus/apps/venus-mark.svg" alt="Venus" className="h-7 w-7 rounded-lg" />
                <span className="text-[15px] font-bold tracking-tight">venus</span>
              </NavLink>
            )}
            <button
              type="button"
              onClick={() => setCollapsed((c) => !c)}
              className="rounded-md p-1.5 text-[var(--ink-muted)] hover:bg-[var(--bg-muted)] hover:text-[var(--ink-primary)]"
              title={collapsed ? "Expand sidebar" : "Collapse sidebar"}
            >
              <PanelLeft className="h-4 w-4" />
            </button>
          </div>

          <nav className="flex-1 space-y-1 overflow-y-auto pr-0.5">
            {websiteId ? (
              <div className="space-y-3">
                <NavLink
                  to="/websites"
                  className="flex items-center gap-2.5 rounded-lg px-2.5 py-2 text-sm text-[var(--ink-secondary)] hover:bg-[var(--bg-muted)] hover:text-[var(--ink-primary)]"
                >
                  <ArrowLeft className="h-4 w-4 shrink-0" />
                  {!collapsed && <span>Websites</span>}
                </NavLink>
                {websiteSections.map((sec) => (
                  <div key={sec.label} className="space-y-0.5">
                    {!collapsed && (
                      <div className="px-2.5 pt-2 pb-1 text-[11px] font-semibold tracking-wider text-[var(--ink-muted)] uppercase">
                        {sec.label}
                      </div>
                    )}
                    {sec.items.map((item) => (
                      <NavLink key={item.id} to={item.to} end={item.end} className={navCls} title={item.label}>
                        <span className="shrink-0">{item.icon}</span>
                        {!collapsed && <span className="truncate">{item.label}</span>}
                      </NavLink>
                    ))}
                  </div>
                ))}
              </div>
            ) : (
              <div className="space-y-1">
                {mainLinks.map((item) => (
                  <NavLink key={item.id} to={item.to} className={navCls} title={item.label}>
                    <span className="shrink-0">{item.icon}</span>
                    {!collapsed && <span className="truncate">{item.label}</span>}
                  </NavLink>
                ))}
              </div>
            )}
          </nav>
        </div>

        <div className="mt-2 space-y-1 border-t border-[var(--border-subtle)] pt-2">
          <NavLink to="/settings" className={navCls} title="Settings">
            <Settings className="h-4 w-4 shrink-0" />
            {!collapsed && <span>Settings</span>}
          </NavLink>
          {user.isAdmin && (
            <NavLink to="/admin" className={navCls} title="Admin">
              <Shield className="h-4 w-4 shrink-0" />
              {!collapsed && <span>Admin</span>}
            </NavLink>
          )}
          <div className={`flex items-center ${collapsed ? "flex-col gap-1" : "justify-between"} px-1.5 pt-1`}>
            {!collapsed && (
              <div className="flex min-w-0 items-center gap-2">
                <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-[var(--accent)] text-xs font-bold text-[var(--accent-ink,#14120F)]">
                  {user.username.slice(0, 1).toUpperCase()}
                </span>
                <span className="truncate text-xs font-medium text-[var(--ink-secondary)]">{user.username}</span>
              </div>
            )}
            <div className="flex items-center gap-0.5">
              <button
                type="button"
                onClick={() => setThemeState(toggleTheme())}
                className="rounded-md p-1.5 text-[var(--ink-muted)] hover:bg-[var(--bg-muted)] hover:text-[var(--ink-primary)]"
                title={theme === "dark" ? "Switch to Light mode" : "Switch to Dark mode"}
              >
                {theme === "dark" ? <Sun className="h-4 w-4 text-[var(--accent)]" /> : <Moon className="h-4 w-4" />}
              </button>
              <button
                type="button"
                onClick={logout}
                className="rounded-md p-1.5 text-[var(--ink-muted)] hover:bg-[var(--bg-muted)] hover:text-[var(--negative)]"
                title="Sign out"
              >
                <LogOut className="h-4 w-4" />
              </button>
            </div>
          </div>
        </div>
      </aside>

      {/* Main Column */}
      <div className="flex min-w-0 flex-1 flex-col">
        {/* Compact mobile bar */}
        <header className="flex items-center justify-between border-b border-[var(--border-subtle)] bg-[var(--bg-card)] px-4 py-2.5 lg:hidden">
          <NavLink to="/dashboard" className="flex items-center gap-2">
            <img src="/apps/venus/apps/venus-mark.svg" alt="Venus" className="h-6 w-6 rounded-md" />
            <span className="text-sm font-bold">venus</span>
          </NavLink>
          <div className="flex items-center gap-2 text-xs">
            <NavLink to="/dashboard" className="rounded px-2 py-1 hover:bg-[var(--bg-muted)]">Dashboard</NavLink>
            <NavLink to="/websites" className="rounded px-2 py-1 hover:bg-[var(--bg-muted)]">Websites</NavLink>
            <button
              type="button"
              onClick={() => setThemeState(toggleTheme())}
              className="rounded p-1.5 hover:bg-[var(--bg-muted)]"
            >
              {theme === "dark" ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
            </button>
          </div>
        </header>

        <main className="mx-auto w-full max-w-[1380px] flex-1 p-4 sm:p-6">
          <Outlet />
        </main>
      </div>

      <a href="/master/" id="orbit-master-link" className="orbit-floating-hub" title="Orbit Hub">
        <img src="/pulsar/brand-assets/logo_thumbnail.svg" alt="Orbit" width={24} height={24} />
      </a>
    </div>
  );
}
