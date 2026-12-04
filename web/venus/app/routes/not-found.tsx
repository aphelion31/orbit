import { Link } from "react-router";

export default function NotFoundRoute() {
  return (
    <div className="grid min-h-dvh place-items-center bg-[var(--bg-canvas)] p-6 text-center">
      <div className="venus-card max-w-sm p-8">
        <div className="text-3xl font-bold text-[var(--accent)]">404</div>
        <h1 className="mt-2 text-lg font-semibold">Page not found</h1>
        <Link to="/dashboard" className="venus-btn-primary mt-5 inline-flex rounded-lg px-4 py-2 text-xs">
          Back to Dashboard
        </Link>
      </div>
    </div>
  );
}
