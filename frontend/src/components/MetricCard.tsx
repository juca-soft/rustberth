import { useState, type ReactNode } from "react";
import { cx } from "./ui";

interface Point {
  t: number;
  v: number;
}

const HIGH = 90;
const H = 56;

function Frame({ label, icon, value, detail, high, children }: { label: string; icon: ReactNode; value: string; detail: string; high: boolean; children: ReactNode }) {
  return (
    <div className="rounded-box bg-frame p-1 ring-1 ring-line ring-inset">
      <p className="flex h-9 items-center gap-2 px-4 text-[13px] font-medium text-fg2">
        <span className="text-fg3">{icon}</span>
        {label}
        {high && <span className="ml-auto text-xs font-semibold text-warn">Quase no limite</span>}
      </p>
      <div className="overflow-hidden rounded-inner bg-surface ring-1 ring-line">
        <div className="flex items-baseline justify-between gap-3 px-4 pt-3.5">
          <span className="text-2xl font-semibold tracking-[-0.02em] tabular-nums">{value}</span>
          <span className="truncate text-[13px] text-fg3 tabular-nums">{detail}</span>
        </div>
        {children}
      </div>
    </div>
  );
}

/** Uso agora e na última hora, de 0 a 100%. Passar o mouse mostra o valor daquele momento. */
export function TrendCard({ label, icon, now, detail, points }: { label: string; icon: ReactNode; now: number; detail: string; points: Point[] }) {
  const [at, setAt] = useState<number | null>(null);
  const start = points[0]?.t ?? 0;
  const span = Math.max(1, (points[points.length - 1]?.t ?? 1) - start);
  const x = (p: Point) => ((p.t - start) / span) * 100;
  const y = (v: number) => H - 2 - (Math.min(100, Math.max(0, v)) / 100) * (H - 6);
  const line = points.map((p, i) => `${i ? "L" : "M"}${x(p).toFixed(2)} ${y(p.v).toFixed(2)}`).join("");
  const hover = at === null ? null : points[at];
  const values = points.map((p) => p.v);
  const summary = values.length > 1 ? `. Na última hora, de ${Math.round(Math.min(...values))}% a ${Math.round(Math.max(...values))}%` : "";

  return (
    <Frame
      label={label}
      icon={icon}
      high={now >= HIGH}
      value={`${Math.round(hover ? hover.v : now)}%`}
      detail={hover ? new Date(hover.t * 1000).toLocaleTimeString("pt-BR", { timeStyle: "short" }) : detail}
    >
      <div
        role="img"
        aria-label={`${label}: ${Math.round(now)}% agora${summary}`}
        className="relative mt-2"
        style={{ height: H }}
        onPointerLeave={() => setAt(null)}
        onPointerMove={(e) => {
          const box = e.currentTarget.getBoundingClientRect();
          const t = start + ((e.clientX - box.left) / box.width) * span;
          let best = 0;
          points.forEach((p, i) => {
            if (Math.abs(p.t - t) < Math.abs(points[best].t - t)) best = i;
          });
          if (points.length > 1) setAt(best);
        }}
      >
        {points.length > 1 && (
          <svg viewBox={`0 0 100 ${H}`} preserveAspectRatio="none" className="size-full">
            <path d={`${line}L100 ${H}L0 ${H}Z`} fill="var(--c-primary)" fillOpacity="0.1" />
            <path d={line} fill="none" stroke="var(--c-primary)" strokeWidth="2" strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
          </svg>
        )}
        {hover && (
          <>
            <span className="pointer-events-none absolute inset-y-0 w-px bg-line-strong" style={{ left: `${x(hover)}%` }} />
            <span className="pointer-events-none absolute size-2.5 -translate-1/2 rounded-full bg-primary ring-2 ring-surface" style={{ left: `${x(hover)}%`, top: y(hover.v) }} />
          </>
        )}
      </div>
    </Frame>
  );
}

/** Uma parte de um todo que muda devagar, como o disco. */
export function MeterCard({ label, icon, percent, detail }: { label: string; icon: ReactNode; percent: number; detail: string }) {
  const high = percent >= HIGH;
  return (
    <Frame label={label} icon={icon} high={high} value={`${Math.round(percent)}%`} detail={detail}>
      <div className="mt-2 flex items-center px-4" style={{ height: H }}>
        <div role="meter" aria-label={label} aria-valuenow={Math.round(percent)} aria-valuemin={0} aria-valuemax={100} className="h-2 w-full overflow-hidden rounded-full bg-primary/15">
          <div className={cx("h-full rounded-full transition-[width] duration-500 ease-out", high ? "bg-warn" : "bg-primary")} style={{ width: `${percent}%` }} />
        </div>
      </div>
    </Frame>
  );
}
