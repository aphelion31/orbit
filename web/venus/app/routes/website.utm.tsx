import { useEffect, useState } from "react";
import { useParams } from "react-router";
import { MetricBarList, type ChartPoint } from "~/components/Charts";
import { WebsiteHeader, useWebsiteContext } from "~/components/WebsiteHeader";
import { apiFetch } from "~/lib/api";

const UTM_TYPES = ["utm_source", "utm_medium", "utm_campaign", "utm_content", "utm_term"];

export default function WebsiteUtmRoute() {
  const { websiteId } = useParams();
  const { website, activeVisitors, preset, setPreset, range } = useWebsiteContext(websiteId);
  const [kind, setKind] = useState("utm_source");
  const [items, setItems] = useState<ChartPoint[]>([]);

  useEffect(() => {
    if (!websiteId) return;
    void apiFetch<ChartPoint[]>(`/api/websites/${websiteId}/utm/metrics`, {
      query: { ...range, type: kind },
    })
      .then((res) => setItems(Array.isArray(res) ? res : []))
      .catch(() => setItems([]));
  }, [websiteId, kind, range.startAt, range.endAt]);

  if (!websiteId) return null;

  return (
    <div className="space-y-4">
      <WebsiteHeader
        websiteId={websiteId}
        website={website}
        activeVisitors={activeVisitors}
        preset={preset}
        onPresetChange={setPreset}
        subtitle="UTM Campaigns"
      />

      <div className="venus-card p-5">
        <div className="mb-4 flex flex-wrap gap-1.5 border-b border-[var(--border-subtle)] pb-3">
          {UTM_TYPES.map((t) => (
            <button
              key={t}
              type="button"
              onClick={() => setKind(t)}
              className={`rounded-lg px-3 py-1.5 text-xs font-medium ${
                kind === t ? "bg-[var(--accent)] text-[#14120F]" : "bg-[var(--bg-muted)]"
              }`}
            >
              {t}
            </button>
          ))}
        </div>
        <MetricBarList title={kind} items={items} />
      </div>
    </div>
  );
}
