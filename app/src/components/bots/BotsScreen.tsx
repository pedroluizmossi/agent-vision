import { ActionButton } from "../ActionButton";
import { useState } from "react";
import { MenuItem } from "@ui-sdk/react/menu";
import { useNavigate } from "@tanstack/react-router";
import { DeleteBot, useBotPause } from "./BotActions";
import { ActionMenu } from "../menus/ActionMenu";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { BugIcon, CalendarClockIcon, FileTextIcon, GitCommitHorizontalIcon, GitMergeIcon, GitPullRequestIcon, InboxIcon, MessageSquarePlusIcon, PlusIcon, SparklesIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { BotSummary, Preset, Schedule } from "@/api";
import { RecentRuns } from "@/components/bots/BotRuns";
import { BotsArea, PRIMARY } from "@/components/bots/BotsArea";
import { EntityAvatar } from "@/components/EntityAvatar";
import { BOT_TEMPLATES, type BotTemplateId } from "@/lib/bots";
import { runAction } from "@/lib/actions";
import { cx } from "@/lib/cx";
import { triggerChips, type TriggerChip } from "@/lib/bots-overview";
import { useBotSummaries, usePresets, useSchedules } from "@/lib/daemon";
import { validateRootSearch } from "@/router-search";
import { targetsBot } from "@/lib/schedules";
import { dateTime, fromNow, relative } from "@/lib/format";
import { useNow } from "@/hooks/use-now";
import { defineControl } from "@/lib/control-actions";

const historyAction = defineControl("botsScreen.history", "bots.tab.history");
const toggleAction = defineControl("botsScreen.toggle", "contextMenu.actions");
const deleteAction = defineControl("botsScreen.delete", "docbot.settings.delete");
const templateAction = defineControl("botsScreen.template", "contextMenu.actions");


const TEMPLATE_ICON: Record<BotTemplateId, typeof PlusIcon> = {
  docs_review: FileTextIcon,
  pr_review: GitPullRequestIcon,
  failure_investigator: BugIcon,
  item_triage: InboxIcon,
  daily_report: CalendarClockIcon,
  blank: SparklesIcon,
};

const CHIP_ICON: Record<TriggerChip["kind"], typeof PlusIcon> = {
  pull_opened: GitPullRequestIcon,
  pull_updated: GitCommitHorizontalIcon,
  pull_merged: GitMergeIcon,
  task_failed: BugIcon,
  work_item_added: InboxIcon,
  schedule: CalendarClockIcon,
};

/** `#/bots`: os bots em cartões (gatilhos ligados e últimas execuções); sem nenhum, os modelos para começar. */
export function BotsScreen() {
  const { t } = useTranslation();
  const summaries = useBotSummaries();
  const schedules = useSchedules().data ?? [];
  const presets = usePresets().data ?? [];
  const list = summaries.data ?? [];
  return (
    <BotsArea
      title={t("bots.screen.title")}
      subtitle={t("bots.screen.subtitle")}
      actions={list.length > 0 && (
        <Button onClick={() => runAction("bots.new")} className={PRIMARY}>
          <PlusIcon aria-hidden className="size-4" /> <span>{t("bots.action.new")}</span>
        </Button>
      )}
    >
      {summaries.isError ? (
        <p role="alert" className="text-failed text-sm">{summaries.error.message}</p>
      ) : summaries.isPending ? (
        <p role="status" className="av-shimmer text-muted-fg text-sm">{t("docbot.loading")}</p>
      ) : list.length === 0 ? (
        <EmptyBots />
      ) : (
        <ul aria-label={t("bots.screen.list")} className="grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(min(100%,24rem),1fr))]">
          {list.map((summary) => <BotCard key={summary.bot.id} summary={summary} schedules={schedules} presets={presets} />)}
        </ul>
      )}
    </BotsArea>
  );
}

function BotCard({ summary, schedules, presets }: { summary: BotSummary; schedules: readonly Schedule[]; presets: readonly Preset[] }) {
  const { t } = useTranslation();
  const now = useNow(60_000);
  // Campos novos do resumo podem faltar num daemon mais antigo.
  const { bot, last_run = null, next_schedule = null } = summary;
  const [deleting, setDeleting] = useState(false);
  const navigate = useNavigate();
  const { save, toggle } = useBotPause(bot);
  const running = summary.running ?? 0;
  const pending = summary.pending ?? 0;
  const recent = summary.recent ?? [];
  const chips = triggerChips(t, bot, schedules);
  const agent = presets.find((p) => p.id === bot.preset_id);
  // Nenhum ligado, mas há gatilhos ou agendamentos desligados: dizer isso, não "só quando você pede".
  const allOff = (bot.triggers ?? []).length > 0 || schedules.some((s) => targetsBot(s, bot.id));
  return (
    <ActionMenu target={{ kind: "bot", id: bot.id }} extra={<>
      <MenuItem {...historyAction.item(() => void navigate({ to: "/bots/$botId", params: { botId: bot.id }, search: { tab: "history" } }))}>{t("bots.tab.history")}</MenuItem>
      <MenuItem onSelect={() => runAction("bots.new", { botId: bot.id, step: "triggers" })}>{t("bots.overview.editTriggers")}</MenuItem>
      <MenuItem {...toggleAction.item(toggle, { disabled: save.isPending })}>{t(bot.paused ? "bots.action.resume" : "bots.action.pause")}</MenuItem>
      <MenuItem className="text-failed" {...deleteAction.item(() => setDeleting(true))}>{t("docbot.settings.delete", { name: bot.name })}</MenuItem>
    </>}>
      {deleting && <DeleteBot bot={bot} dismiss={() => setDeleting(false)} />}
      <li aria-label={bot.name} className={cx("border-line flex flex-col gap-3 rounded-lg border p-4", bot.paused && "opacity-75")}>
        <div className="flex items-start gap-4">
          <EntityAvatar avatar={bot.avatar} name={bot.name} size="xl" />
          <div className="flex min-w-0 flex-1 flex-col gap-1.5">
            <Link to="/bots/$botId" params={{ botId: bot.id }} className="hover:text-primary truncate text-base font-semibold no-underline hover:underline">
              {bot.name}
            </Link>
            <BotState paused={bot.paused} running={running} pending={pending} />
            {/* O agent com que o bot roda, com o caminho até ele em Agents. */}
            <span className="text-muted-fg flex min-w-0 items-center gap-1.5 text-xs">
              <span>{t("bots.overview.agent")}:</span>
              {agent ? (
                <Link to="/agents" search={(s) => ({ ...validateRootSearch(s), preset: agent.id })}
                  className="text-fg flex min-w-0 items-center gap-1 no-underline hover:underline">
                  <EntityAvatar avatar={agent.avatar} name={agent.name} size="xs" />
                  <span className="truncate">{agent.name}</span>
                </Link>
              ) : <span>{t("bots.overview.agentNone")}</span>}
            </span>
            {bot.description && <p className="text-muted-fg line-clamp-3 text-sm">{bot.description}</p>}
          </div>
        </div>
        <ul aria-label={t("bots.card.triggers", { name: bot.name })} className="flex flex-wrap gap-1.5">
          {chips.length === 0 ? (
            <li className="text-muted-fg inline-flex items-center gap-1.5 text-xs">
              <MessageSquarePlusIcon aria-hidden className="size-3.5" /> {t(allOff ? "bots.card.triggersOff" : "bots.card.onlyAsk")}
            </li>
          ) : chips.map((chip) => {
            const Icon = CHIP_ICON[chip.kind];
            return (
              <li key={chip.key} title={chip.hint} className="border-line bg-muted/40 inline-flex max-w-full items-center gap-1.5 rounded-pill border px-2 py-0.5 text-xs">
                <Icon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
                <span className="truncate">{chip.text}</span>
              </li>
            );
          })}
        </ul>
        <RecentRuns runs={recent} botName={bot.name} />
        <dl className="text-muted-fg grid grid-cols-[auto_1fr] gap-x-3 gap-y-0.5 text-xs">
          <dt>{t("bots.card.lastRun")}</dt>
          <dd className="tabular-nums" title={last_run ? dateTime(last_run) : undefined}>
            {last_run ? relative(last_run, now) : t("bots.card.never")}
          </dd>
          <dt>{t("bots.card.nextSchedule")}</dt>
          <dd className="tabular-nums" title={next_schedule ? dateTime(next_schedule) : undefined}>
            {next_schedule ? fromNow(next_schedule, now) : t("bots.card.noSchedule")}
          </dd>
        </dl>
        <div className="mt-auto flex flex-wrap gap-2">
          <ActionButton id="bots.run" target={{ kind: "bot", id: bot.id }} icon={MessageSquarePlusIcon} label={t("bots.card.ask", { name: bot.name })} />
        </div>
      </li>
    </ActionMenu>
  );
}

/** Pausado, rodando N e pendências, como pílulas pequenas; nada quando está tudo parado. */
export function BotState({ paused, running, pending }: { paused: boolean; running: number; pending: number }) {
  const { t } = useTranslation();
  return (
    <span className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs">
      {paused && <span className="bg-muted rounded-pill px-2 py-0.5">{t("docbot.paused")}</span>}
      {running > 0 && (
        <span className="text-running inline-flex items-center gap-1.5 font-medium">
          <span aria-hidden className="size-2 animate-pulse rounded-pill bg-current motion-reduce:animate-none" />
          {t("bots.state.running", { count: running })}
        </span>
      )}
      {pending > 0 && <span className="text-cancelled font-medium">{t("bots.state.pending", { count: pending })}</span>}
      {!paused && running === 0 && pending === 0 && <span className="text-muted-fg">{t("bots.state.idle")}</span>}
    </span>
  );
}

/** O estado vazio: os modelos para começar (o passo a passo fica na ajuda "Como funciona", aberta sem bots). */
function EmptyBots() {
  return <TemplatePicker onPick={(template) => runAction("bots.new", { template })} />;
}

/** Os modelos do assistente, como botões grandes; também é o primeiro passo do Novo bot. */
export function TemplatePicker({ selected, onPick }: { selected?: BotTemplateId; onPick: (template: BotTemplateId) => void }) {
  const { t } = useTranslation();
  return (
    <section aria-labelledby="bot-templates" className="flex flex-col gap-2">
      <h2 id="bot-templates" className="text-sm font-semibold">{t("bots.templates.title")}</h2>
      <ul className="grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(15rem,1fr))]">
        {BOT_TEMPLATES.map((id) => {
          const Icon = TEMPLATE_ICON[id];
          return (
            <li key={id} className="flex">
              <Button
                aria-pressed={selected === undefined ? undefined : selected === id}
                {...templateAction.button(() => onPick(id))}
                className="aria-pressed:border-primary aria-pressed:bg-primary/5 flex h-auto w-full flex-col items-start gap-1 p-3 text-left whitespace-normal"
              >
                <span className="flex items-center gap-2 text-sm font-semibold">
                  <Icon aria-hidden className="text-muted-fg size-4" /> {t(`bots.templates.${id}.title`)}
                </span>
                <span className="text-muted-fg text-xs font-normal">{t(`bots.templates.${id}.text`)}</span>
              </Button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
