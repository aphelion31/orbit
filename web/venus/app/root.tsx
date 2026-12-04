import { useEffect } from "react";
import { isRouteErrorResponse, Links, Meta, Outlet, Scripts, ScrollRestoration } from "react-router";
import type { Route } from "./+types/root";
import { AuthProvider } from "./lib/auth";
import { initTheme } from "./lib/theme";
import "./app.css";

const THEME_INIT_SCRIPT = `(function(){try{var p=new URLSearchParams(window.location.search).get("theme");var r=localStorage.getItem("orbit.theme.v1")||localStorage.getItem("orbit_theme_v1");var c=r?JSON.parse(r):null;var m=c&&c.mode;var ot=(m==="dark"||m==="light")?m:(m==="auto"&&window.matchMedia&&window.matchMedia("(prefers-color-scheme: dark)").matches?"dark":(m==="auto"?"light":null));var t=p||ot||localStorage.getItem("venus.theme")||"light";var d=t==="dark";if(d){document.documentElement.classList.add("dark");document.documentElement.style.colorScheme="dark";}else{document.documentElement.classList.remove("dark");document.documentElement.style.colorScheme="light";}if(c&&/^#[0-9a-fA-F]{6}$/.test(c.primary||"")){document.documentElement.style.setProperty("--orbit-loader-accent",c.primary);}if(p){localStorage.setItem("venus.theme",d?"dark":"light");}}catch(e){}})();`;

export function Layout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en">
      <head>
        <meta charSet="utf-8" />
        <meta name="viewport" content="width=device-width, initial-scale=1" />
        <title>Venus · Orbit Analytics</title>
        <link rel="icon" type="image/svg+xml" href="/venus/venus-mark.svg" />
        <link rel="shortcut icon" href="/venus/favicon.ico" />
        <script dangerouslySetInnerHTML={{ __html: THEME_INIT_SCRIPT }} />
        <Meta />
        <Links />
      </head>
      <body className="antialiased">
        {children}
        <ScrollRestoration />
        <Scripts />
      </body>
    </html>
  );
}

export default function App() {
  useEffect(() => {
    initTheme();
  }, []);

  return (
    <AuthProvider>
      <Outlet />
    </AuthProvider>
  );
}

export function HydrateFallback() {
  return (
    <div className="orbit-loader" role="status" aria-label="Memuat Venus Analytics">
      <div className="orbit-loader-badge">
        <div className="orbit-loader-ring" />
        <img
          src="/pulsar/brand-assets/logo_thumbnail.svg"
          alt="Orbit"
          width={24}
          height={24}
          className="orbit-loader-logo"
        />
      </div>
      <span className="orbit-loader-label">Memuat Venus Analytics…</span>
    </div>
  );
}

export function ErrorBoundary({ error }: Route.ErrorBoundaryProps) {
  const title = isRouteErrorResponse(error) ? `${error.status}` : "Something went wrong";
  const detail = isRouteErrorResponse(error)
    ? error.statusText
    : error instanceof Error
      ? error.message
      : "";
  return (
    <main className="mx-auto max-w-xl p-8 text-[var(--ink-primary)]">
      <h1 className="text-lg font-semibold">{title}</h1>
      <p className="mt-2 text-sm text-[var(--ink-secondary)]">{detail}</p>
    </main>
  );
}
