import { useState } from "react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { ActivityIcon, ArrowRightIcon, CircleCheckIcon, CircleXIcon, ClockIcon, EyeIcon, WalletIcon } from "lucide-react";
import { ongoingCount } from "@/api";
import { useNow } from "@/hooks/use-now";
import { runAction } from "@/lib/actions";
import { useCostToday } from "@/lib/cost-today";
import { cx } from "@/lib/cx";
import { useTaskCounts } from "@/lib/daemon";
import { money } from "@/lib/format";
import { isRunning, useJobs } from "@/lib/jobs";
import { hasProcess, useServices } from "@/lib/services";
import { isVisible, useLayout } from "@/lib/tool-windows";
import { useUserSettings } from "@/lib/settings-context";
import { useScope } from "@/lib/workspaces";

function CostToday({ close }: { close?: () => void }) {
  const { t } = useTranslation();
  const { total } = useCostToday(useNow(60_000));
  if (total == null) return null;
  return (
    <Button render={<Link to="/usage" />} onClick={close}
      className="justify-start no-underline gap-2 border-transparent bg-transparent px-2 shadow-none">
      <WalletIcon aria-hidden className="text-muted-fg" />
      <span title={t("router.costTodayTitle")} className="tabular-nums">{t("router.costToday", { cost: money(total) })}</span>
    </Button>
  );
}

export function ActivityButton() {
  const { showActivityButton, showCostToday, toolWindowStripes } = useUserSettings();
  // Com as faixas, a janela Atividade tem o próprio botão, com a contagem.
  if (toolWindowStripes) return null;
  if (!showActivityButton) return showCostToday ? <CostToday /> : null;
  return <ActivitySummary />;
}

/** As tarefas por estado, cada uma com o caminho para a tabela filtrada, e o gasto de hoje. */
export function ActivityCounts({ onPick }: { onPick?: () => void }) {
  const { t, i18n } = useTranslation();
  const { showCostToday } = useUserSettings();
  const scope = useScope();
  const jobs = useJobs().data?.filter(isRunning).length ?? 0;
  const { data: counts } = useTaskCounts(undefined, scope.param);
  const services = useServices().data?.filter(s => scope.includes(s.project_id) && hasProcess(s.status)).length ?? 0;
  const running = ongoingCount(counts);
  const review = counts?.review ?? 0;
  const hint = (["waiting", "blocked"] as const)
    .filter(status => counts?.[status])
    .map(status => t(`task.tree.count.${status}`, { count: counts?.[status] }))
    .join(" · ");
  const rows = [
    { status: "running,waiting,blocked", value: running, name: t("live.running"), Icon: ActivityIcon, tone: "text-running" },
    { status: "queued", value: counts?.queued, name: t("task.status.queued"), Icon: ClockIcon, tone: "text-muted-fg" },
    { status: "review", value: review, name: t("projectView.review"), Icon: EyeIcon, tone: "text-primary" },
    { status: "completed", value: counts?.completed, name: t("activity.completed"), Icon: CircleCheckIcon, tone: "text-completed" },
    { status: "failed", value: counts?.failed, name: t("activity.failures"), Icon: CircleXIcon, tone: "text-failed" },
  ];
  const number = (n: number) => n.toLocaleString(i18n.resolvedLanguage);
  return (
    <>
      <div className="flex flex-col">
        {rows.map(({ status, value, name, Icon, tone }) => (
          <Button key={status} render={<Link to="/tasks" search={s => ({ filter: s.filter, status })} />}
            aria-label={counts && value != null ? `${name} ${number(value)}` : name}
            onClick={onPick} title={status.startsWith("running") && hint ? hint : undefined}
            className="justify-start no-underline gap-2 border-transparent bg-transparent px-2 shadow-none">
            <Icon aria-hidden className={tone} />{name}
            <span className="ml-auto tabular-nums">{counts && value != null ? number(value) : "—"}</span>
          </Button>
        ))}
      </div>
      {(jobs > 0 || services > 0) && (
        <div className="text-muted-fg border-line flex justify-between border-t px-2 pt-2 text-xs">
          <span>{t("activity.globalJobs")} · {number(jobs)}</span>
          <span>{t("activity.services")} · {number(services)}</span>
        </div>
      )}
      {showCostToday && <CostToday close={onPick} />}
    </>
  );
}

function ActivitySummary() {
  const { t, i18n } = useTranslation();
  const [open, setOpen] = useState(false);
  const visible = isVisible(useLayout(), "activity");
  const scope = useScope();
  const jobs = useJobs().data?.filter(isRunning).length ?? 0;
  const { data: counts } = useTaskCounts(undefined, scope.param);
  const services = useServices().data?.filter(s => scope.includes(s.project_id) && hasProcess(s.status)).length ?? 0;
  const running = ongoingCount(counts);
  const total = jobs + running + services;
  const review = counts?.review ?? 0;
  const label = [
    t("activity.title"),
    total > 0 && t("activity.running", { count: total }),
    review > 0 && `${t("projectView.review")} · ${review.toLocaleString(i18n.resolvedLanguage)}`,
  ].filter(Boolean).join(" · ");
  const number = (n: number) => n.toLocaleString(i18n.resolvedLanguage);
  const close = () => setOpen(false);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger aria-label={label} title={label}
        className="text-muted-fg gap-1.5 border-transparent bg-transparent px-2 shadow-none aria-expanded:bg-muted">
        <ActivityIcon aria-hidden className={cx(total > 0 && "text-running", jobs > 0 && "motion-safe:animate-pulse")} />
        {total > 0 && <span className="tabular-nums">{number(total)}</span>}
        {review > 0 && <span className="bg-primary/10 text-primary flex items-center gap-1 rounded-pill px-1.5 text-xs tabular-nums"><EyeIcon aria-hidden className="size-3" />{number(review)}</span>}
      </PopoverTrigger>
      <PopoverContent className="flex w-72 max-w-[90vw] flex-col gap-2">
        <PopoverTitle>{t("activity.title")}</PopoverTitle>
        <ActivityCounts onPick={close} />
        <Button onClick={() => { close(); runAction("view.toggleActivity", undefined, "button"); }}>
          {t(visible ? "activity.hide" : "activity.full")} <ArrowRightIcon aria-hidden />
        </Button>
      </PopoverContent>
    </Popover>
  );
}
