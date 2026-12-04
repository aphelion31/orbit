import { useEffect, useState } from "react";
import { useParams } from "react-router";
import { KpiCard, MetricBarList, type ChartPoint } from "~/components/Charts";
import { WebsiteHeader, useWebsiteContext } from "~/components/WebsiteHeader";
import { apiFetch } from "~/lib/api";
import { formatCompact } from "~/lib/format";

interface AttrItem {
  name: string;
  value: number;
}

interface AttributionResponse {
  referrer: AttrItem[];
  paidAds: AttrItem[];
  utm_source: AttrItem[];
  utm_campaign: AttrItem[];
  total: { pageviews: number; visitors: number; visits: number };
}

const mapItems = (arr: AttrItem[] | undefined): ChartPoint[] =>
  (arr ?? []).map((x) => ({ x: x.name, y: x.value }));

export default function WebsiteAttributionRoute() {
  const { websiteId } = useParams();
  const { website, activeVisitors, preset, setPreset, range } = useWebsiteContext(websiteId);
  const [model, setModel] = useState<"first-click" | "last-click">("first-click");
  const [step, setStep] = useState("checkout");
  const [data, setData] = useState<AttributionResponse | null>(null);

  useEffect(() => {
    if (!websiteId) return;
    void apiFetch<AttributionResponse>(`/api/websites/${websiteId}/attribution`, {
      query: { ...range, model, type: step.startsWith("/") ? "path" : "event", step },
    })
      .then(setData)
      .catch(() => setData(null));
  }, [websiteId, model, step, range.startAt, range.endAt]);

  if (!websiteId) return null;

  return (
    <div className="space-y-4">
      <WebsiteHeader
        websiteId={websiteId}
        website={website}
        activeVisitors={activeVisitors}
        preset={preset}
        onPresetChange={setPreset}
        subtitle="Attribution"
      />

      <div className="venus-card flex flex-wrap items-center gap-3 p-4 text-xs">
        <div className="flex rounded-lg bg-[var(--bg-muted)] p-0.5">
          {(["first-click", "last-click"] as const).map((m) => (
            <button
              key={m}
              type="button"
              onClick={() => setModel(m)}
              className={`rounded-md px-3 py-1.5 font-medium ${
                model === m ? "bg-[var(--bg-card)] text-[var(--ink-primary)]" : "text-[var(--ink-secondary)]"
              }`}
            >
              {m}
            </button>
          ))}
        </div>
        <div className="flex items-center gap-2">
          <span className="font-semibold text-[var(--ink-secondary)]">Conversion goal:</span>
          <input
            value={step}
            onChange={(e) => setStep(e.target.value)}
            placeholder="checkout or /pricing"
            className="venus-input px-3 py-1.5 text-xs"
          />
        </div>
      </div>

      <div className="grid grid-cols-3 gap-3">
        <KpiCard label="Converting Visitors" value={formatCompact(data?.total?.visitors)} />
        <KpiCard label="Converting Visits" value={formatCompact(data?.total?.visits)} />
        <KpiCard label="Views" value={formatCompact(data?.total?.pageviews)} />
      </div>

      <div className="grid gap-4 lg:grid-cols-2">
        <div className="venus-card p-5">
          <h2 className="mb-3 text-sm font-bold">Referrers</h2>
          <MetricBarList title="Referrer" items={mapItems(data?.referrer)} />
        </div>
        <div className="venus-card p-5">
          <h2 className="mb-3 text-sm font-bold">UTM Source</h2>
          <MetricBarList title="Source" items={mapItems(data?.utm_source)} />
        </div>
        <div className="venus-card p-5">
          <h2 className="mb-3 text-sm font-bold">UTM Campaign</h2>
          <MetricBarList title="Campaign" items={mapItems(data?.utm_campaign)} />
        </div>
        <div className="venus-card p-5">
          <h2 className="mb-3 text-sm font-bold">Paid Ads</h2>
          <MetricBarList title="Channel" items={mapItems(data?.paidAds)} />
        </div>
      </div>
    </div>
  );
}
