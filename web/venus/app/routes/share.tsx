import { useEffect, useState } from "react";
import { useParams } from "react-router";
import { WebsiteOverviewView } from "./website.overview";
import { apiFetch } from "~/lib/api";

export default function ShareRoute() {
  const { slug } = useParams();
  const [resolved, setResolved] = useState<{ id: string; token: string } | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!slug) return;
    void apiFetch<{ id: string; websiteId?: string; token: string }>(`/api/share/${slug}`)
      .then((res) => setResolved({ id: res.websiteId ?? res.id, token: res.token }))
      .catch((err) => setError(err instanceof Error ? err.message : "Share link not found"));
  }, [slug]);

  if (error) {
    return (
      <div className="grid min-h-dvh place-items-center bg-[var(--bg-canvas)] p-6 text-center">
        <div className="venus-card max-w-sm p-6">
          <h1 className="text-lg font-semibold">Unavailable</h1>
          <p className="mt-1 text-xs text-[var(--ink-secondary)]">{error}</p>
        </div>
      </div>
    );
  }

  if (!resolved) {
    return (
      <div className="grid min-h-dvh place-items-center bg-[var(--bg-canvas)] text-sm text-[var(--ink-secondary)]">
        Loading shared dashboard...
      </div>
    );
  }

  return (
    <div className="min-h-dvh bg-[var(--bg-canvas)] p-4 sm:p-6">
      <div className="mx-auto max-w-[1320px]">
        <WebsiteOverviewView websiteId={resolved.id} shareToken={resolved.token} />
      </div>
    </div>
  );
}
