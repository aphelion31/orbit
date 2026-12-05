import { useEffect } from "react";
import { isRouteErrorResponse, Links, Meta, Outlet, Scripts, ScrollRestoration } from "react-router";
import type { Route } from "./+types/root";
import { AuthProvider } from "./lib/auth";
import { initTheme } from "./lib/theme";
import "./app.css";

const THEME_INIT_SCRIPT = `(function(){try{var q=new URLSearchParams(window.location.search).get("theme");var r=localStorage.getItem("orbit.theme.v2.venus");var c=r?JSON.parse(r):null;var m=q||(c&&c.mode)||localStorage.getItem("venus.theme")||"auto";var d=m==="dark"?true:(m==="light"?false:Boolean(window.matchMedia&&window.matchMedia("(prefers-color-scheme: dark)").matches));var el=document.documentElement;if(d){el.classList.add("dark");el.style.colorScheme="dark";}else{el.classList.remove("dark");el.style.colorScheme="light";}el.dataset.orbitRadius=(c&&c.radius)||"md";var p=(c&&/^#[0-9a-fA-F]{6}$/.test(c.primary||""))?c.primary.toUpperCase():"#C89228";el.style.setProperty("--orbit-loader-accent",p);var n=parseInt(p.slice(1),16),R=(n>>16)&255,G=(n>>8)&255,B=n&255;el.style.setProperty("--accent-ink",(0.299*R+0.587*G+0.114*B)/255>0.3?"#14120F":"#FFFFFF");if(p!=="#C89228"){el.style.setProperty("--accent",p);el.style.setProperty("--accent-soft","rgba("+R+","+G+","+B+","+(d?0.2:0.14)+")");el.style.setProperty("--chart-primary",p);}if(!d&&c&&/^#[0-9a-fA-F]{6}$/.test(c.surface||"")){el.style.setProperty("--bg-canvas",c.surface);}if(q){localStorage.setItem("venus.theme",d?"dark":"light");}}catch(e){}})();`;

export function Layout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en">
      <head>
        <meta charSet="utf-8" />
        <meta name="viewport" content="width=device-width, initial-scale=1" />
        <title>Venus · Orbit Analytics</title>
        <link rel="icon" type="image/svg+xml" href="/apps/venus/apps/venus-mark.svg" />
        <link rel="shortcut icon" href="/apps/venus/favicon.ico" />
        <script dangerouslySetInnerHTML={{ __html: THEME_INIT_SCRIPT }} />
        <script src="/api/v1/orbit/session-bar.js" defer />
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
          src="/apps/venus/apps/venus-mark.svg"
          alt="Venus"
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
