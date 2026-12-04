import { useState } from "react";
import { ArrowDownRight, ArrowUpRight } from "lucide-react";
import { formatCompact, formatShortDate } from "~/lib/format";

export interface ChartPoint {
  x: string;
  y: number;
}

export function KpiCard({
  label,
  value,
  delta,
  reverseDelta,
}: {
  label: string;
  value: string;
  delta?: string | null;
  reverseDelta?: boolean;
  positive?: boolean;
}) {
  const isNeg = delta ? delta.startsWith("-") : false;
  const good = reverseDelta ? isNeg : !isNeg;
  return (
    <div className="venus-card flex flex-col justify-between p-4">
      <div className="text-xs font-medium text-[var(--ink-secondary)]">{label}</div>
      <div className="mt-2 flex items-baseline justify-between gap-2">
        <div className="tabular-nums text-2xl font-bold tracking-tight text-[var(--ink-primary)] sm:text-[28px]">
          {value}
        </div>
        {delta && delta !== "0%" && (
          <span
            className="inline-flex items-center gap-0.5 rounded-full px-2 py-0.5 tabular-nums text-xs font-semibold"
            style={{
              backgroundColor: good ? "var(--positive-soft)" : "var(--negative-soft)",
              color: good ? "var(--positive)" : "var(--negative)",
            }}
          >
            {isNeg ? <ArrowDownRight className="h-3 w-3" /> : <ArrowUpRight className="h-3 w-3" />}
            {delta}
          </span>
        )}
      </div>
    </div>
  );
}

export function PageviewsBarChart({
  pageviews,
  sessions,
  height = 280,
}: {
  pageviews: ChartPoint[];
  sessions: ChartPoint[];
  height?: number;
}) {
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);

  const sessionMap = new Map(sessions.map((s) => [s.x, s.y]));
  const points = pageviews.map((p) => ({
    x: p.x,
    views: p.y,
    visitors: sessionMap.get(p.x) ?? 0,
  }));

  if (points.length === 0) {
    return (
      <div className="flex h-64 items-center justify-center text-sm text-[var(--ink-muted)]">
        No traffic recorded in selected range
      </div>
    );
  }

  const maxVal = Math.max(10, ...points.map((p) => p.views));
  const w = 960;
  const h = height;
  const padL = 44;
  const padR = 16;
  const padT = 16;
  const padB = 28;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;
  const step = plotW / points.length;
  const barW = Math.max(4, Math.min(26, step * 0.64));

  const gridTicks = [0, 0.25, 0.5, 0.75, 1];
  const labelStride = Math.max(1, Math.ceil(points.length / 8));

  return (
    <div className="relative select-none">
      <div className="mb-2 flex items-center justify-between text-xs text-[var(--ink-secondary)]">
        <div className="flex items-center gap-4">
          <span className="flex items-center gap-1.5">
            <span className="h-2.5 w-2.5 rounded-xs bg-[var(--chart-secondary)]" />
            Views
          </span>
          <span className="flex items-center gap-1.5">
            <span className="h-2.5 w-2.5 rounded-xs bg-[var(--chart-primary)]" />
            Visitors
          </span>
        </div>
        {hoverIdx !== null && points[hoverIdx] && (
          <div className="rounded-md border border-[var(--border-subtle)] bg-[var(--bg-muted)] px-2.5 py-1 tabular-nums text-xs">
            <span className="font-semibold text-[var(--ink-primary)]">
              {formatShortDate(points[hoverIdx].x)}
            </span>
            <span className="mx-2 text-[var(--ink-muted)]">•</span>
            <span>{formatCompact(points[hoverIdx].views)} views</span>
            <span className="mx-1.5 text-[var(--ink-muted)]">/</span>
            <span className="font-semibold text-[var(--accent)]">
              {formatCompact(points[hoverIdx].visitors)} visitors
            </span>
          </div>
        )}
      </div>

      <svg viewBox={`0 0 ${w} ${h}`} className="w-full overflow-visible">
        {gridTicks.map((t) => {
          const y = padT + plotH * (1 - t);
          return (
            <g key={t}>
              <line
                x1={padL}
                x2={w - padR}
                y1={y}
                y2={y}
                stroke="var(--border-subtle)"
                strokeDasharray={t === 0 ? undefined : "3 3"}
              />
              <text
                x={padL - 8}
                y={y + 4}
                textAnchor="end"
                className="fill-[var(--ink-muted)] text-[11px] tabular-nums"
              >
                {formatCompact(Math.round(maxVal * t))}
              </text>
            </g>
          );
        })}

        {points.map((pt, i) => {
          const cx = padL + i * step + step / 2;
          const x = cx - barW / 2;
          const totalH = (pt.views / maxVal) * plotH;
          const visH = Math.min(totalH, (pt.visitors / maxVal) * plotH);
          const extraH = Math.max(0, totalH - visH);
          const isHovered = hoverIdx === i;

          return (
            <g
              key={pt.x + i}
              onMouseEnter={() => setHoverIdx(i)}
              onMouseLeave={() => setHoverIdx(null)}
              className="cursor-pointer"
            >
              <rect
                x={padL + i * step}
                y={padT}
                width={step}
                height={plotH}
                fill={isHovered ? "var(--accent-soft)" : "transparent"}
                rx={3}
              />
              {extraH > 0 && (
                <rect
                  x={x}
                  y={padT + plotH - totalH}
                  width={barW}
                  height={extraH}
                  fill="var(--chart-secondary)"
                  opacity={0.78}
                  rx={2}
                />
              )}
              {visH > 0 && (
                <rect
                  x={x}
                  y={padT + plotH - visH}
                  width={barW}
                  height={visH}
                  fill="var(--chart-primary)"
                  rx={2}
                />
              )}
              {i % labelStride === 0 && (
                <text
                  x={cx}
                  y={h - 6}
                  textAnchor="middle"
                  className="fill-[var(--ink-muted)] text-[11px]"
                >
                  {formatShortDate(pt.x)}
                </text>
              )}
            </g>
          );
        })}
      </svg>
    </div>
  );
}

export function MiniSparkline({ points }: { points: ChartPoint[] }) {
  if (!points || points.length === 0) {
    return <div className="h-10 w-full rounded bg-[var(--bg-muted)]/60" />;
  }
  const max = Math.max(1, ...points.map((p) => p.y));
  const w = 220;
  const h = 44;
  const step = w / points.length;
  return (
    <svg viewBox={`0 0 ${w} ${h}`} className="h-11 w-full">
      {points.map((p, idx) => {
        const bh = Math.max(3, (p.y / max) * (h - 6));
        return (
          <rect
            key={p.x + idx}
            x={idx * step + 1}
            y={h - bh}
            width={Math.max(2, step - 2)}
            height={bh}
            rx={1.5}
            fill="var(--chart-primary)"
            opacity={0.85}
          />
        );
      })}
    </svg>
  );
}

export function MetricBarList({
  title,
  items,
  formatLabel,
}: {
  title: string;
  items: { x: string; y: number }[];
  formatLabel?: (v: string) => string;
}) {
  const total = items.reduce((acc, it) => acc + it.y, 0);
  const max = Math.max(1, ...items.map((it) => it.y));

  if (items.length === 0) {
    return <div className="py-10 text-center text-sm text-[var(--ink-muted)]">No data available</div>;
  }

  return (
    <div className="space-y-1.5">
      <div className="flex items-center justify-between px-2 pb-1 text-[11px] font-semibold tracking-wider text-[var(--ink-muted)] uppercase">
        <span>{title}</span>
        <span>Visitors</span>
      </div>
      {items.slice(0, 10).map((item) => {
        const pctWidth = Math.max(3, (item.y / max) * 100);
        const share = total > 0 ? Math.round((item.y / total) * 100) : 0;
        const label = formatLabel ? formatLabel(item.x) : item.x || "(none)";
        return (
          <div key={item.x + item.y} className="relative flex items-center justify-between rounded-md px-2.5 py-1.5 text-sm">
            <div
              className="pointer-events-none absolute inset-y-0 left-0 rounded-md"
              style={{
                width: `${pctWidth}%`,
                backgroundColor: "var(--accent-soft)",
                borderLeft: "2px solid var(--accent)",
              }}
            />
            <span className="relative z-10 max-w-[70%] truncate font-medium text-[var(--ink-primary)]" title={label}>
              {label}
            </span>
            <div className="relative z-10 flex items-center gap-3 tabular-nums">
              <span className="font-semibold text-[var(--ink-primary)]">{formatCompact(item.y)}</span>
              <span className="w-9 text-right text-xs text-[var(--ink-muted)]">{share}%</span>
            </div>
          </div>
        );
      })}
    </div>
  );
}

export function WeeklyHeatmap({ grid }: { grid: number[][] }) {
  const days = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
  const flat = grid.flat();
  const max = Math.max(1, ...flat);

  return (
    <div className="space-y-2">
      <div className="grid grid-cols-[44px_1fr] gap-2 text-xs">
        <div />
        <div className="grid grid-cols-7 text-center text-[11px] font-medium text-[var(--ink-muted)]">
          {days.map((d) => (
            <span key={d}>{d}</span>
          ))}
        </div>
      </div>
      <div className="space-y-1">
        {Array.from({ length: 24 }, (_, hr) => (
          <div key={hr} className="grid grid-cols-[44px_1fr] items-center gap-2">
            <span className="text-right tabular-nums text-[10px] text-[var(--ink-muted)]">
              {hr % 3 === 0 ? `${String(hr).padStart(2, "0")}:00` : ""}
            </span>
            <div className="grid grid-cols-7 gap-1">
              {days.map((_, dow) => {
                const val = grid[dow]?.[hr] ?? 0;
                const ratio = val / max;
                const opacity = val === 0 ? 0.08 : 0.22 + ratio * 0.78;
                return (
                  <div
                    key={dow}
                    title={`${days[dow]} ${String(hr).padStart(2, "0")}:00 — ${val} visitors`}
                    className="h-3 rounded-xs"
                    style={{
                      backgroundColor: val === 0 ? "var(--bg-muted)" : "var(--accent)",
                      opacity: val === 0 ? 1 : opacity,
                    }}
                  />
                );
              })}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
