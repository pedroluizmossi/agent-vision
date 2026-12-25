import { createContext, useContext, useMemo, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { api } from "@/api";
import { AgentImageTask } from "@/components/AgentImage";
import { count } from "@/lib/format";
import { isInside } from "@/lib/agent-panel";

const MAX_POINTS = 5000;
const H = 100;

/** A posição do mouse vale para todos os gráficos do painel que têm o mesmo eixo. */
const Hover = createContext<{ x: number | null; set: (x: number | null) => void }>({ x: null, set: () => {} });
export function ChartHover({ children }: { children: ReactNode }) {
  const [x, set] = useState<number | null>(null);
  return <Hover value={useMemo(() => ({ x, set }), [x])}>{children}</Hover>;
}

type Points = [number, number][];

/** As duas colunas de um JSON da pasta da tarefa: o agent aponta o arquivo que mediu em vez de copiar os números. */
function useSeries(file: string | undefined, x: string, y: string) {
  const task = useContext(AgentImageTask);
  const { data, error } = useQuery({
    queryKey: ["spec-series", task, file],
    queryFn: async () => JSON.parse((await api.taskFile(task!, file!)).text) as Record<string, unknown>,
    enabled: !!task && !!file && isInside(file),
    staleTime: Number.POSITIVE_INFINITY,
    retry: false,
  });
  const points = useMemo<Points | null>(() => {
    const xs = data?.[x], ys = data?.[y];
    if (!Array.isArray(xs) || !Array.isArray(ys)) return null;
    return xs.slice(0, MAX_POINTS).flatMap((v, i) => (Number.isFinite(v) && Number.isFinite(ys[i]) ? [[v, ys[i]] as [number, number]] : []));
  }, [data, x, y]);
  return { points, failed: (!!file && !isInside(file)) || !!error || (!!data && !points) };
}

function niceStep(span: number) {
  const raw = span / 3, unit = 10 ** Math.floor(Math.log10(raw));
  return ([1, 2, 2.5, 5, 10].find((n) => n * unit >= raw) ?? 10) * unit;
}

const nearest = (points: Points, x: number) => points.reduce((best, p) => (Math.abs(p[0] - x) < Math.abs(best[0] - x) ? p : best), points[0]!);

export interface LineChartProps {
  label: string;
  file: string;
  x: string;
  y: string;
  name: string;
  unit?: string | null;
  xUnit?: string | null;
  reference?: { name: string; file: string } | null;
  limit?: { label: string; value: number } | null;
}

export function LineChart({ label, file, x, y, name, unit, xUnit, reference, limit }: LineChartProps) {
  const { t } = useTranslation();
  const main = useSeries(file, x, y);
  const other = useSeries(reference?.file, x, y);
  const hover = useContext(Hover);
  if (main.failed || other.failed) return <p className="text-failed text-xs">{t("agentPanel.chart.error", { label, file: main.failed ? file : reference?.file })}</p>;
  const points = main.points;
  if (!points?.length) return <div role="status" className="av-shimmer bg-muted h-24 rounded-md" aria-label={label} />;
  const ref = other.points ?? [];
  const values = [...points, ...ref].map((p) => p[1]).concat(limit ? [limit.value] : [], 0);
  const step = niceStep(Math.max(...values) - Math.min(...values) || 1);
  const low = Math.floor(Math.min(...values) / step) * step, high = Math.ceil(Math.max(...values) / step) * step;
  const right = Math.max(points.at(-1)![0], ref.at(-1)?.[0] ?? 0) || 1;
  const px = (v: number) => (v / right) * 100, py = (v: number) => H - ((v - low) / (high - low)) * H;
  const path = (list: Points) => list.map((p, i) => `${i ? "L" : "M"}${px(p[0]).toFixed(2)} ${py(p[1]).toFixed(2)}`).join("");
  const ticks = Array.from({ length: Math.round((high - low) / step) + 1 }, (_, i) => low + i * step);
  const text = (v: number) => `${count(Math.round(v * 100) / 100)}${unit ? ` ${unit}` : ""}`;
  const at = hover.x === null ? null : Math.min(hover.x, right);
  const here = at === null || at > points.at(-1)![0] + 2 ? null : nearest(points, at);
  const there = at === null || !ref.length || at > ref.at(-1)![0] + 2 ? null : nearest(ref, at);
  const peak = (list: Points) => list.reduce((a, b) => (b[1] > a[1] ? b : a));
  return (
    <figure className="min-w-0 space-y-1" aria-label={[label, t("agentPanel.chart.max", { name, value: text(peak(points)[1]) }), ref.length > 0 && t("agentPanel.chart.max", { name: reference!.name, value: text(peak(ref)[1]) })].filter(Boolean).join(". ")}>
      <figcaption className="flex flex-wrap items-baseline justify-between gap-x-3 text-xs">
        <span className="text-fg font-medium">{label}{unit && <span className="text-muted-fg font-normal"> ({unit})</span>}</span>
        <span className="text-muted-fg flex flex-wrap gap-x-3 tabular-nums">
          <span className="flex items-center gap-1.5"><i aria-hidden className="bg-running inline-block h-0.5 w-3" />{name}{here && ` ${text(here[1])}`}</span>
          {limit && <span className="flex items-center gap-1.5"><i aria-hidden className="border-muted-fg inline-block w-4 border-t-2 border-dashed" />{limit.label}</span>}
          {reference && <span className="flex items-center gap-1.5"><i aria-hidden className="bg-muted-fg/60 inline-block h-0.5 w-3" />{reference.name}{there && ` ${text(there[1])}`}</span>}
        </span>
      </figcaption>
      <div className="flex gap-2">
        <div aria-hidden className="text-muted-fg relative h-24 w-8 shrink-0 text-[10px] tabular-nums">
          {ticks.map((v) => <span key={v} className="absolute right-0 -translate-y-1/2" style={{ top: `${py(v)}%` }}>{count(Math.round(v * 100) / 100)}</span>)}
        </div>
        <div className="relative h-24 min-w-0 flex-1 cursor-crosshair"
          onPointerMove={(e) => { const box = e.currentTarget.getBoundingClientRect(); hover.set(((e.clientX - box.left) / box.width) * right); }}
          onPointerLeave={() => hover.set(null)}>
          <svg aria-hidden viewBox={`0 0 100 ${H}`} preserveAspectRatio="none" className="absolute inset-0 size-full overflow-visible" fill="none">
            {ticks.map((v) => <line key={v} x1="0" x2="100" y1={py(v)} y2={py(v)} className="stroke-line" vectorEffect="non-scaling-stroke" />)}
            {limit && <line x1="0" x2="100" y1={py(limit.value)} y2={py(limit.value)} className="stroke-muted-fg" strokeWidth="1.5" strokeDasharray="6 4" vectorEffect="non-scaling-stroke" />}
            {ref.length > 0 && <path d={path(ref)} className="stroke-muted-fg/60" strokeWidth="2" strokeLinejoin="round" vectorEffect="non-scaling-stroke" />}
            <path d={path(points)} className="stroke-running" strokeWidth="2" strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
          </svg>
          {at !== null && <span aria-hidden className="bg-fg/50 pointer-events-none absolute inset-y-0 w-px" style={{ left: `${px(at)}%` }} />}
          {here && <span aria-hidden className="bg-running ring-surface pointer-events-none absolute size-2 -translate-1/2 rounded-pill ring-2" style={{ left: `${px(here[0])}%`, top: `${py(here[1])}%` }} />}
        </div>
      </div>
      {xUnit && <p aria-hidden className="text-muted-fg flex justify-between pl-10 text-[10px] tabular-nums"><span>0 {xUnit}</span>{at !== null && <span>{Math.round(at)} {xUnit}</span>}<span>{Math.round(right)} {xUnit}</span></p>}
    </figure>
  );
}
