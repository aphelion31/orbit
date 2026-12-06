import { isRouteErrorResponse, Links, Meta, Outlet, Scripts, ScrollRestoration } from "react-router";
import type { Route } from "./+types/root";
import "./app.css";

const THEME_INIT_SCRIPT = `(function(){try{var s=localStorage.getItem("klyro.theme")||"auto";var d=s==="dark"?true:(s==="light"?false:Boolean(window.matchMedia&&window.matchMedia("(prefers-color-scheme: dark)").matches));var el=document.documentElement;if(d){el.classList.add("dark");el.style.colorScheme="dark";}else{el.classList.remove("dark");el.style.colorScheme="light";}}catch(e){}})();`;

export function Layout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en">
      <head>
        <meta charSet="utf-8" />
        <meta name="viewport" content="width=device-width, initial-scale=1" />
        <title>Klyro · One link. Anywhere.</title>
        <link rel="icon" type="image/svg+xml" href="/tools/klyro/klyro-mark.svg" />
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
  return <Outlet />;
}

export function HydrateFallback() {
  return (
    <div className="orbit-loader" role="status" aria-label="Loading Orbit Klyro">
      <div className="orbit-loader-badge">
        <div className="orbit-loader-ring" />
        <img
          src="/tools/klyro/klyro-mark.svg"
          alt="Klyro"
          width={24}
          height={24}
          className="orbit-loader-logo"
        />
      </div>
      <span className="orbit-loader-label">Orbit · Klyro</span>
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
      <h1 className="text-lg font-medium">{title}</h1>
      <p className="mt-2 text-sm text-[var(--ink-secondary)]">{detail}</p>
    </main>
  );
}
