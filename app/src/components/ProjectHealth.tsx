import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { toast } from "@ui-sdk/react/toast";
import { ArrowDownIcon, ArrowUpIcon, ClipboardCopyIcon, EqualIcon, HeartPulseIcon } from "lucide-react";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { AGENT_LABEL, type DeliveryGroup, type HealthGroup, type HealthNumbers, type Project, type ProjectHealth as Health } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { count, elapsed, money, relative, shortId } from "@/lib/format";
import { cx } from "@/lib/cx";
import i18n from "@/lib/i18n";
import { taskTitle } from "@/lib/task-actions";
import {
  healthMarkdown,
  HEALTH_PERIODS, change, sortGroups, validPeriod,
  type HealthPeriod, type HealthSort, type HealthSortKey,
} from "@/lib/project-health";
import { useCostDisplay } from "@/lib/cost";
import { useCheckSuites, useProjectHealth, useSetProjectCheck } from "@/lib/daemon";
import { AgentChip } from "./StatusBadge";
import { ContinuousWork } from "./ContinuousWork";

const percent = (ratio: number) => `${count(Math.round(ratio * 100))}%`;
const seconds = (s: number | null) => (s == null ? "—" : elapsed(s * 1000));

const NONE: HealthNumbers = { tasks: 0, success: null, cost: 0, avg_cost: null, median_duration: null };
/** Enquanto a resposta não chega. */
const EMPTY: Health = { current: NONE, previous: NONE, groups: [], days: [], failures: [], deliveries: [] };

/** Como os agents estão indo no projeto: números do período, comparação, agents, falhas e custo por dia. */
export function ProjectHealth({ project }: { project: Project }) {
  const { t } = useTranslation();
  const [saved, setSaved] = usePersistentState<number>("av.projectHealth.period", 30);
  const period = validPeriod(saved);
  const [sort, setSort] = useState<HealthSort>({ key: "cost", dir: "desc" });
  const costMode = useCostDisplay();
  const health = useProjectHealth(project.id, period, costMode);
  const summary = health.data ?? EMPTY;
  const groupLabel = (g: Pick<HealthGroup, "agent" | "model">) => `${AGENT_LABEL[g.agent]} ${g.model ?? t("usage.defaultModel")}`;
  const rows = sortGroups(summary.groups, sort, groupLabel);
  const toggle = (key: HealthSortKey) =>
    setSort(sort.key === key ? { key, dir: sort.dir === "asc" ? "desc" : "asc" } : { key, dir: key === "group" ? "asc" : "desc" });
  const { current, previous } = summary;
  const now = Date.now();

  return (
    <section aria-labelledby="pv-health" className="border-line flex flex-col gap-4 rounded-lg border p-4">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <h2 id="pv-health" className="flex items-center gap-2 text-sm font-medium">
          <HeartPulseIcon aria-hidden className="text-muted-fg size-4" /> {t("projectHealth.title")}
        </h2>
        <Button className="ms-auto" onClick={() => {
          const md = healthMarkdown(summary, project.name, period, { money, percent, seconds: (v) => seconds(v), group: groupLabel }, (k, v) => String(t(k, v ?? {})));
          void navigator.clipboard.writeText(md).then(() => toast.success(t("projectHealth.copied")));
        }}>
          <ClipboardCopyIcon aria-hidden /> {t("projectHealth.copy")}
        </Button>
        <SegmentedControl aria-label={t("usage.period")} value={String(period)}
          onValueChange={(v) => v && setSaved(Number(v) as HealthPeriod)}>
          <SegmentedControlIndicator />
          {HEALTH_PERIODS.map((p) => (
            <SegmentedControlItem key={p} value={String(p)}>{t("usage.days", { count: p })}</SegmentedControlItem>
          ))}
        </SegmentedControl>
      </header>

      {health.isError && <p role="alert" className="text-failed text-sm">{t("usage.error")}</p>}

      <dl aria-label={t("projectHealth.numbers")} className="grid grid-cols-2 gap-3 md:grid-cols-5">
        <HealthNumber label={t("projectHealth.tasks")} value={count(current.tasks)}
          delta={<Delta ratio={change(current.tasks, previous.tasks)} good={null} period={period} />} />
        <HealthNumber label={t("projectHealth.success")} value={current.success == null ? "—" : percent(current.success)}
          delta={<Delta points={current.success == null || previous.success == null ? null : current.success - previous.success} good="up" period={period} />} />
        <HealthNumber label={t("projectHealth.cost")} value={money(current.cost)}
          delta={<Delta ratio={change(current.cost, previous.cost)} good="down" period={period} />} />
        <HealthNumber label={t("projectHealth.avgCost")} value={current.avg_cost == null ? "—" : money(current.avg_cost)}
          delta={<Delta ratio={change(current.avg_cost, previous.avg_cost)} good="down" period={period} />} />
        <HealthNumber label={t("projectHealth.duration")} value={seconds(current.median_duration)}
          delta={<Delta ratio={change(current.median_duration, previous.median_duration)} good="down" period={period} />} />
      </dl>

      <CostChart days={summary.days} total={current.cost} period={period} />

      <div className="grid gap-6 lg:grid-cols-2">
        <div className="flex flex-col gap-2">
          <h3 id="pv-health-agents" className="text-sm font-medium">{t("projectHealth.byAgent")}</h3>
          {rows.length === 0 ? <p className="text-muted-fg text-sm">{t("projectHealth.empty")}</p> : (
            <div className="overflow-x-auto">
              <table aria-labelledby="pv-health-agents" className="w-full text-left text-sm">
                <thead className="text-muted-fg text-xs">
                  <tr>
                    {(["group", "tasks", "success", "cost", "duration"] as const).map((key) => (
                      <th key={key} className={cx("py-1 font-medium", key !== "group" && "text-right")}
                        aria-sort={sort.key === key ? (sort.dir === "asc" ? "ascending" : "descending") : "none"}>
                        <button type="button" onClick={() => toggle(key)} className="hover:text-fg inline-flex items-center gap-1">
                          {t(`projectHealth.col.${key}`)}
                          {sort.key === key && (sort.dir === "asc"
                            ? <ArrowUpIcon aria-hidden className="size-3" />
                            : <ArrowDownIcon aria-hidden className="size-3" />)}
                        </button>
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {rows.map((g) => (
                    <tr key={`${g.agent} ${g.model ?? ""}`} className="border-line border-t">
                      <td className="py-1">
                        <span className="flex min-w-0 items-center gap-2">
                          <AgentChip agent={g.agent} />
                          <span className="truncate font-mono text-xs">{g.model ?? t("usage.defaultModel")}</span>
                        </span>
                      </td>
                      <td className="py-1 text-right tabular-nums">{count(g.tasks)}</td>
                      <td className="py-1 text-right tabular-nums">{g.success == null ? "—" : percent(g.success)}</td>
                      <td className="py-1 text-right tabular-nums">{money(g.cost)}</td>
                      <td className="py-1 text-right tabular-nums">{seconds(g.median_duration)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>

        <section aria-labelledby="pv-health-failures" className="flex flex-col gap-2">
          <h3 id="pv-health-failures" className="text-sm font-medium">{t("projectHealth.failures")}</h3>
          {summary.failures.length === 0 ? <p className="text-muted-fg text-sm">{t("projectHealth.noFailures")}</p> : (
            <ul className="flex flex-col gap-1 text-sm">
              {summary.failures.map((task) => (
                <li key={task.id} className="flex flex-wrap items-center gap-x-2">
                  <Link to="/tasks/$taskId" params={{ taskId: task.id }} className="min-w-0 flex-1 truncate">{taskTitle(task)}</Link>
                  {task.failure && <span className="text-failed text-xs">{t(`failure.${task.failure}.title`)}</span>}
                  <span className="text-muted-fg font-mono text-xs">{shortId(task.id)}</span>
                  <span className="text-muted-fg text-xs">{relative(task.finished_at ?? task.created_at, now)}</span>
                </li>
              ))}
            </ul>
          )}
        </section>
      </div>

      <Deliveries project={project} groups={summary.deliveries} />
      <ContinuousWork project={project} />

      <p className="text-muted-fg text-xs">{t("projectHealth.hint")}</p>
    </section>
  );
}

const NO_SUITE = "none";
const CUSTOM_SUITE = "custom";

/**
 * O que aconteceu com as entregas das tarefas planejadas, por CLI e modelo, e a suíte que o daemon roda antes
 * de aceitar a declaração. É registro: nada no app escolhe agent por estes números.
 */
function Deliveries({ project, groups }: { project: Project; groups: DeliveryGroup[] }) {
  const { t } = useTranslation();
  const setCheck = useSetProjectCheck();
  const suites = useCheckSuites();
  const options = [
    { value: NO_SUITE, label: t("projectHealth.deliveries.noSuite") }, ...suites,
    { value: CUSTOM_SUITE, label: t("projectHealth.deliveries.customSuite") },
  ];
  // O comando próprio só vale depois de salvo: escolher "outro comando" abre o campo, sem gravar nada.
  const [custom, setCustom] = useState<string | null>(null);
  const selected = custom != null ? CUSTOM_SUITE : project.check ?? NO_SUITE;
  const command = custom ?? project.check_command ?? "";
  const save = (check: string | null, line?: string) => setCheck.mutate({ id: project.id, check, command: line }, {
    onSuccess: () => setCustom(null),
    onError: (error: Error) => toast.error(t("projectHealth.deliveries.suiteError"), { description: error.message }),
  });
  const of = (part: number, whole: number) => (whole === 0 ? "—" : `${count(part)}/${count(whole)}`);
  return (
    <section aria-labelledby="pv-health-deliveries" className="flex flex-col gap-2">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div className="min-w-0">
          <h3 id="pv-health-deliveries" className="text-sm font-medium">{t("projectHealth.deliveries.title")}</h3>
          <p className="text-muted-fg text-xs">{t("projectHealth.deliveries.hint")}</p>
        </div>
        <label className="flex min-w-0 flex-col gap-1 text-xs">
          <span className="text-muted-fg">{t("projectHealth.deliveries.suite")}</span>
          <Select value={selected} items={options} disabled={setCheck.isPending}
            onValueChange={(value) => {
              if (!value) return;
              if (value === CUSTOM_SUITE) setCustom(project.check_command ?? "");
              else save(value === NO_SUITE ? null : value);
            }}>
            <SelectTrigger aria-label={t("projectHealth.deliveries.suite")}><SelectValue /></SelectTrigger>
            <SelectContent>{options.map((s) => <SelectItem key={s.value} value={s.value}>{s.label}</SelectItem>)}</SelectContent>
          </Select>
          {selected === CUSTOM_SUITE && (
            <form className="flex gap-1" onSubmit={(event) => {
              event.preventDefault();
              if (command.trim()) save(CUSTOM_SUITE, command.trim());
            }}>
              <Input className="min-w-0 flex-1 font-mono text-xs" aria-label={t("projectHealth.deliveries.command")}
                placeholder="pnpm test" value={command} onValueChange={setCustom} />
              <Button type="submit" disabled={setCheck.isPending || !command.trim() || command.trim() === project.check_command}>
                {t("projectHealth.deliveries.saveCommand")}
              </Button>
            </form>
          )}
        </label>
      </div>
      {groups.length === 0 ? <p className="text-muted-fg text-sm">{t("projectHealth.deliveries.empty")}</p> : (
        <div className="overflow-x-auto">
          <table aria-labelledby="pv-health-deliveries" className="w-full text-left text-sm">
            <thead className="text-muted-fg text-xs">
              <tr>
                <th className="py-1 font-medium">{t("projectHealth.col.group")}</th>
                {(["delivered", "accepted", "firstTry", "returned", "checks", "reviews", "cost"] as const).map((key) => (
                  <th key={key} className="py-1 ps-3 text-right font-medium whitespace-nowrap">{t(`projectHealth.deliveries.col.${key}`)}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {groups.map((g) => (
                <tr key={`${g.agent} ${g.model ?? ""}`} className="border-line border-t">
                  <td className="py-1">
                    <span className="flex min-w-0 items-center gap-2">
                      <AgentChip agent={g.agent} />
                      <span className="truncate font-mono text-xs">{g.model ?? t("usage.defaultModel")}</span>
                    </span>
                  </td>
                  <td className="py-1 ps-3 text-right tabular-nums">{count(g.delivered)}</td>
                  <td className="py-1 ps-3 text-right tabular-nums">{count(g.accepted)}</td>
                  <td className="py-1 ps-3 text-right tabular-nums">{of(g.first_try, g.accepted)}</td>
                  <td className="py-1 ps-3 text-right tabular-nums">{count(g.returned)}</td>
                  <td className="py-1 ps-3 text-right tabular-nums">{of(g.checks_first, g.checks)}</td>
                  <td className="py-1 ps-3 text-right tabular-nums">{of(g.reviews_approved, g.reviews)}</td>
                  <td className="py-1 ps-3 text-right tabular-nums whitespace-nowrap">
                    {g.accepted_cost == null || g.accepted === 0 ? "—" : money(g.accepted_cost / g.accepted)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}

function HealthNumber({ label, value, delta }: { label: string; value: string; delta: ReactNode }) {
  return (
    <div className="flex flex-col">
      <dt className="text-muted-fg text-xs">{label}</dt>
      <dd className="flex items-baseline gap-2">
        <span data-av-figure className="text-lg font-semibold tabular-nums">{value}</span>
        {delta}
      </dd>
    </div>
  );
}

/**
 * Variação contra o período anterior: `ratio` é relativa, `points` é diferença de proporções.
 * `good` diz para que lado é melhora (`null`: nenhum, fica neutro).
 */
function Delta({ ratio, points, good, period }: { ratio?: number | null; points?: number | null; good: "up" | "down" | null; period: number }) {
  const { t } = useTranslation();
  const diff = ratio ?? points ?? null;
  if (diff == null) return null;
  const rounded = Math.round(Math.abs(diff) * 100);
  const value = ratio != null ? `${count(rounded)}%` : t("projectHealth.points", { value: count(rounded) });
  if (rounded === 0) {
    return (
      <span role="img" aria-label={t("projectHealth.same", { days: period })} title={t("projectHealth.same", { days: period })}
        className="text-muted-fg inline-flex items-center text-xs">
        <EqualIcon aria-hidden className="size-3" />
      </span>
    );
  }
  const up = diff > 0;
  const label = t(up ? "projectHealth.up" : "projectHealth.down", { value, days: period });
  const tone = good == null ? "text-muted-fg" : (up === (good === "up")) ? "text-completed" : "text-failed";
  const Icon = up ? ArrowUpIcon : ArrowDownIcon;
  return (
    <span role="img" aria-label={label} title={label} className={cx("inline-flex items-center gap-0.5 text-xs tabular-nums", tone)}>
      <Icon aria-hidden className="size-3" />
      <span aria-hidden>{value}</span>
    </span>
  );
}

function CostChart({ days, total, period }: { days: { day: string; cost: number }[]; total: number; period: number }) {
  const { t } = useTranslation();
  const max = Math.max(0, ...days.map((d) => d.cost));
  const dayFormat = new Intl.DateTimeFormat(i18n.resolvedLanguage, { day: "numeric", month: "short" });
  const width = days.length * 10;
  const height = 40;
  return (
    <figure className="flex flex-col gap-1">
      <figcaption className="text-muted-fg text-xs">{t("projectHealth.chart")}</figcaption>
      <svg role="img" aria-label={t("projectHealth.chartLabel", { total: money(total), days: period })}
        viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none" className="h-12 w-full">
        <line x1={0} x2={width} y1={height - 0.5} y2={height - 0.5} className="stroke-line" strokeWidth={1} vectorEffect="non-scaling-stroke" />
        {max > 0 && days.map((d, i) => {
          const h = (d.cost / max) * (height - 2);
          return (
            <rect key={d.day} x={i * 10 + 1} y={height - h} width={8} height={h} className="fill-primary">
              <title>{`${dayFormat.format(new Date(`${d.day}T12:00:00`))}: ${money(d.cost)}`}</title>
            </rect>
          );
        })}
      </svg>
    </figure>
  );
}
