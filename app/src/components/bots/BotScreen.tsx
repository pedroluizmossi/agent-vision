import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { AgentCard } from "@/components/bots/AgentCard";
import { Link, useNavigate } from "@tanstack/react-router";
import {
  CalendarClockIcon,
  ChevronLeftIcon,
  GitPullRequestIcon,
  MessageSquarePlusIcon,
  PauseIcon,
  PencilIcon,
  PlayIcon,
  ScanSearchIcon,
  Trash2Icon,
} from "lucide-react";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle, AlertDialogTrigger } from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Tabs, TabsList, TabsPanel, TabsTab } from "@ui-sdk/react/tabs";
import { ApiError, isSettled, type Bot, type DocRequest } from "@/api";
import { EntityAvatar } from "@/components/EntityAvatar";
import { PRIMARY } from "@/components/bots/BotsArea";
import { RunRow } from "@/components/bots/BotRuns";
import { BotState } from "@/components/bots/BotsScreen";
import { LinkEnds } from "@/components/bots/LinksScreen";
import { RequestStateBadge, VerdictBadge } from "@/components/docbot/DocbotBadges";
import { PendingList } from "@/components/docbot/PendingList";
import { RequestReport } from "@/components/docbot/RequestReport";
import { BOT_TABS, botInputOf, botSentences, missingRefs, linkSentences, linkTitle, reviewsDocs, scheduleLine, triggerText, type BotTab } from "@/lib/bots";
import { runCommand } from "@/lib/commands";
import { cx } from "@/lib/cx";
import {
  useBot,
  useBotEvents,
  useBotPending,
  useBotRequests,
  useBotRuns,
  useDeleteBot,
  usePresets,
  useProjects,
  useSaveBot,
  useSchedules,
} from "@/lib/daemon";
import { linkInputOf, projectName, pullLabel, shortSha, showsEventText } from "@/lib/docbot";
import { dateTime, money, percent, relative, count } from "@/lib/format";
import { RUN_ORIGINS, botStats } from "@/lib/bot-stats";
import { targetsBot } from "@/lib/schedules";
import { validateRootSearch } from "@/router-search";
import { useCostDisplay } from "@/lib/cost";

/**
 * A tela de um bot (`#/bots/<id>`): o cabeçalho com "Pedir ao bot" e as abas. Pedidos de PR e Pendências só
 * aparecem quando o bot revisa documentação ou já tem pedidos. A aba e o pedido abertos ficam na URL.
 */
export function BotScreen({ botId, tab, requestId, onNavigate }: {
  botId: string;
  tab: BotTab;
  requestId: string | undefined;
  onNavigate: (next: { tab?: BotTab; request?: string }) => void;
}) {
  const { t } = useTranslation();
  const bot = useBot(botId);
  // As consultas do bot esperam ele existir: um bot apagado não fica respondendo 404 a cada volta do intervalo.
  const requests = useBotRequests(botId, bot.isSuccess);
  const runs = useBotRuns(botId, bot.isSuccess);
  const docs = !!bot.data && (reviewsDocs(bot.data) || (requests.data?.length ?? 0) > 0);
  const pending = useBotPending(botId, docs);
  const pendingCount = (pending.data ?? []).reduce((n, group) => n + group.gaps.length, 0);
  const running = (runs.data ?? []).filter((task) => !isSettled(task.status)).length;

  if (bot.isError) {
    return bot.error instanceof ApiError && bot.error.status === 404
      ? <DeletedBot botId={botId} />
      : <p role="alert" className="text-failed p-8 text-sm">{bot.error.message}</p>;
  }
  if (!bot.data) return <p role="status" className="av-shimmer text-muted-fg p-8 text-sm">{t("docbot.loading")}</p>;
  const current = !docs && (tab === "requests" || tab === "pending") ? "overview" : tab;

  return (
    <section className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-4 py-6 md:px-8">
      <Link to="/bots" className="text-muted-fg hover:text-fg inline-flex w-fit items-center gap-1 text-xs no-underline">
        <ChevronLeftIcon aria-hidden className="size-3.5" /> {t("bots.screen.back")}
      </Link>
      <BotHeader bot={bot.data} running={running} pending={pendingCount} docs={docs} />

      <Tabs value={current} onValueChange={(value) => {
        const next = BOT_TABS.find((v) => v === value);
        if (next) onNavigate({ tab: next, request: next === "requests" ? requestId : undefined });
      }} className="flex min-h-0 flex-1 flex-col">
        <TabsList aria-label={t("docbot.screen.tabs")} className="mb-3 shrink-0">
          <TabsTab value="overview">{t("bots.tab.overview")}</TabsTab>
          <TabsTab value="runs">
            {t("bots.tab.runs")}
            {running > 0 && <span className="text-running ms-1.5 tabular-nums">{running}</span>}
          </TabsTab>
          {docs && <TabsTab value="requests">{t("bots.tab.requests")}</TabsTab>}
          {docs && (
            <TabsTab value="pending">
              {t("docbot.screen.pending")}
              {pendingCount > 0 && <span className="text-muted-fg ms-1.5 tabular-nums">{pendingCount}</span>}
            </TabsTab>
          )}
          <TabsTab value="history">{t("bots.tab.history")}</TabsTab>
        </TabsList>
        <TabsPanel value="overview" className="min-h-0 flex-1"><Overview bot={bot.data} /></TabsPanel>
        <TabsPanel value="runs" className="min-h-0 flex-1">
          <Runs botId={botId} onRequests={docs ? () => onNavigate({ tab: "requests" }) : undefined} />
        </TabsPanel>
        {docs && (
          <TabsPanel value="requests" className="min-h-0 flex-1">
            <RequestsTab botId={botId} requestId={requestId} onOpen={(id) => onNavigate({ tab: "requests", request: id })} />
          </TabsPanel>
        )}
        {docs && (
          <TabsPanel value="pending" className="min-h-0 flex-1">
            <PendingList botId={botId} onOpen={(id) => onNavigate({ tab: "requests", request: id })} />
          </TabsPanel>
        )}
        <TabsPanel value="history" className="min-h-0 flex-1"><History botId={botId} /></TabsPanel>
      </Tabs>
    </section>
  );
}

/** O bot não existe mais (o selo de uma tarefa antiga leva aqui): as tarefas dele continuam na lista de tarefas. */
function DeletedBot({ botId }: { botId: string }) {
  const { t } = useTranslation();
  return (
    <section className="flex flex-col items-start gap-3 px-4 py-6 md:px-8">
      <h1 className="text-xl font-semibold">{t("bots.screen.deleted")}</h1>
      <p className="text-muted-fg text-sm">{t("bots.screen.deletedHint")}</p>
      <div className="flex flex-wrap gap-2">
        <Button render={<Link to="/bots" search={(s) => validateRootSearch(s)} />}>
          <ChevronLeftIcon aria-hidden className="size-4" /> {t("bots.screen.back")}
        </Button>
        <Button render={<Link to="/tasks" search={(s) => ({ ...validateRootSearch(s), bot: botId })} />}>
          {t("bots.screen.deletedRuns")}
        </Button>
      </div>
    </section>
  );
}

function BotHeader({ bot, running, pending, docs }: { bot: Bot; running: number; pending: number; docs: boolean }) {
  const { t } = useTranslation();
  const save = useSaveBot();
  const known = { presets: usePresets().data, projects: useProjects().data };
  const missing = missingRefs(botInputOf(bot), known);
  return (
    <header className="flex flex-wrap items-start justify-between gap-4">
      <div className="flex min-w-0 items-start gap-4">
        <EntityAvatar avatar={bot.avatar} name={bot.name} size="lg" />
        <div className="flex min-w-0 flex-col gap-1">
          <h1 className="text-xl font-semibold">{bot.name}</h1>
          {bot.description && <p className="text-muted-fg max-w-3xl text-sm">{bot.description}</p>}
          <BotState paused={bot.paused} running={running} pending={pending} />
        </div>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button onClick={() => runCommand("bot-run", { botId: bot.id })} className={PRIMARY}>
          <MessageSquarePlusIcon aria-hidden className="size-4" /> <span>{t("bots.action.ask")}</span>
        </Button>
        {docs && (
          <Button onClick={() => runCommand("docbot-analyze", { botId: bot.id })}>
            <ScanSearchIcon aria-hidden className="size-4" /> <span>{t("docbot.screen.analyze")}</span>
          </Button>
        )}
        <Button disabled={save.isPending} onClick={() => save.mutate({ id: bot.id, input: { ...botInputOf(bot, known), paused: !bot.paused } })}>
          {bot.paused ? <PlayIcon aria-hidden className="size-4" /> : <PauseIcon aria-hidden className="size-4" />}
          <span>{bot.paused ? t("bots.action.resume") : t("bots.action.pause")}</span>
        </Button>
        <Button onClick={() => runCommand("bot-wizard", { botId: bot.id })}>
          <PencilIcon aria-hidden className="size-4" /> <span>{t("bots.action.edit")}</span>
        </Button>
        <DeleteBot bot={bot} />
      </div>
      {missing.map((field) => <p key={field} className="text-cancelled basis-full text-sm">{t(`bots.missing.${field}`)}</p>)}
      {save.error && <p role="alert" className="text-failed basis-full text-sm">{save.error.message}</p>}
    </header>
  );
}

function DeleteBot({ bot }: { bot: Bot }) {
  const { t } = useTranslation();
  const remove = useDeleteBot();
  const navigate = useNavigate();
  return (
    <AlertDialog>
      <AlertDialogTrigger aria-label={t("docbot.settings.delete", { name: bot.name })} title={t("docbot.settings.delete", { name: bot.name })}>
        <Trash2Icon aria-hidden className="size-4" />
      </AlertDialogTrigger>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("bots.delete.title", { name: bot.name })}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">{t("bots.delete.hint")}</AlertDialogDescription>
        {remove.error && <p role="alert" className="text-failed text-sm">{remove.error.message}</p>}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("docbot.cancel")}</AlertDialogClose>
          <Button className="text-failed" disabled={remove.isPending} data-agent-confirm={t("bots.delete.title", { name: bot.name })}
            onClick={() => void remove.mutateAsync(bot.id).then(() => navigate({ to: "/bots" }), () => undefined)}>
            {t("bots.delete.confirm")}
          </Button>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function Overview({ bot }: { bot: Bot }) {
  const { t } = useTranslation();
  const projects = useProjects().data;
  const presets = usePresets().data;
  const schedules = (useSchedules().data ?? []).filter((s) => targetsBot(s, bot.id));
  const sentences = botSentences(t, botInputOf(bot), { projects, presets, links: bot.links, schedules });
  const triggers = bot.triggers ?? [];
  return (
    <div className="grid gap-4 xl:grid-cols-2">
      <Block title={t("bots.overview.summary")}>
        <ul className="flex list-disc flex-col gap-1 ps-5 text-sm">
          {sentences.map((sentence, i) => <li key={`${i}:${sentence}`}>{sentence}</li>)}
        </ul>
      </Block>
      <Block title={t("bots.overview.stats")}>
        <BotStatsView botId={bot.id} />
      </Block>
      <Block
        title={t("bots.overview.agent")}
        action={bot.preset_id ? (
          <Link to="/agents" search={(s) => ({ ...validateRootSearch(s), preset: bot.preset_id ?? undefined })} className="text-muted-fg hover:text-fg text-xs">
            {t("bots.overview.manageAgent")}
          </Link>
        ) : undefined}
      >
        <AgentCard preset={presets?.find((p) => p.id === bot.preset_id)} />
      </Block>
      <Block title={t("bots.overview.mission")}>
        {bot.instructions?.trim()
          ? <p className="text-sm whitespace-pre-wrap">{bot.instructions}</p>
          : <p className="text-muted-fg text-sm">{t("bots.overview.noMission")}</p>}
      </Block>
      <Block
        title={t("bots.overview.links")}
        action={<Link to="/links" className="text-muted-fg hover:text-fg text-xs">{t("bots.overview.manageLinks")}</Link>}
      >
        {bot.links.length === 0 ? (
          <p className="text-muted-fg text-sm">{t("bots.overview.noLinks")}</p>
        ) : (
          <ul className="flex flex-col gap-2">
            {bot.links.map((link) => (
              <li key={link.id} className="border-line flex flex-col gap-1 rounded-lg border p-3">
                <span className="text-sm font-medium">{linkTitle(link, projects)}</span>
                <LinkEnds link={link} />
                <span className="text-muted-fg text-xs">{linkSentences(t, linkInputOf(link), projects).slice(1).join(" ")}</span>
              </li>
            ))}
          </ul>
        )}
      </Block>
      <Block
        title={t("bots.overview.triggers")}
        action={(
          <Button onClick={() => runCommand("schedule-edit", { botId: bot.id })} className="text-xs">
            <CalendarClockIcon aria-hidden className="size-3.5" /> <span>{t("schedules.action.new")}</span>
          </Button>
        )}
      >
        <ul className="flex flex-col gap-1.5 text-sm">
          <li className="flex items-start gap-2">
            <MessageSquarePlusIcon aria-hidden className="text-muted-fg mt-0.5 size-3.5 shrink-0" />
            <span>{t("bots.trigger.direct.short")}</span>
          </li>
          {triggers.map((trigger) => (
            <li key={trigger.id} className={cx("flex items-start gap-2", !trigger.enabled && "text-muted-fg")}>
              <GitPullRequestIcon aria-hidden className="text-muted-fg mt-0.5 size-3.5 shrink-0" />
              <span>{triggerText(t, trigger)}{!trigger.enabled && ` · ${t("bots.trigger.off")}`}</span>
            </li>
          ))}
          {schedules.map((schedule) => (
            <li key={schedule.id} className={cx("flex items-start gap-2", !schedule.enabled && "text-muted-fg")}>
              <CalendarClockIcon aria-hidden className="text-muted-fg mt-0.5 size-3.5 shrink-0" />
              <span>
                <Link to="/schedules" className="font-medium">{schedule.name}</Link>: {scheduleLine(t, schedule)}
                {!schedule.enabled && ` · ${t("schedules.row.off")}`}
              </span>
            </li>
          ))}
        </ul>
        {(triggers.some((tr) => !tr.enabled) || schedules.some((s) => !s.enabled)) && (
          <Button className="mt-2 w-fit text-xs" onClick={() => runCommand("bot-wizard", { botId: bot.id, step: "triggers" })}>
            <PencilIcon aria-hidden className="size-3.5" /> <span>{t("bots.overview.editTriggers")}</span>
          </Button>
        )}
        {bot.home_project && (
          <p className="text-muted-fg mt-2 text-xs">{t("bots.overview.home", { project: projectName(projects, bot.home_project) })}</p>
        )}
      </Block>
    </div>
  );
}

/** Os números das últimas execuções do bot (as que a aba Execuções também lê). */
function BotStatsView({ botId }: { botId: string }) {
  const { t } = useTranslation();
  const runs = useBotRuns(botId).data;
  const display = useCostDisplay();
  if (!runs) return <p className="text-muted-fg text-sm">{t("bots.stats.loading")}</p>;
  const stats = botStats(runs, display);
  if (!stats.runs) return <p className="text-muted-fg text-sm">{t("bots.stats.none")}</p>;
  const origins = RUN_ORIGINS.filter((origin) => stats.origins[origin] > 0);
  return (
    <div className="flex flex-col gap-2 text-sm">
      <dl className="grid grid-cols-3 gap-2">
        <div className="flex flex-col">
          <dt className="text-muted-fg text-xs">{t("bots.stats.runs")}</dt>
          <dd className="font-medium tabular-nums">{count(stats.runs)}</dd>
        </div>
        <div className="flex flex-col">
          <dt className="text-muted-fg text-xs">{t("bots.stats.success")}</dt>
          <dd className="font-medium tabular-nums">{stats.successRate == null ? "—" : percent(stats.successRate * 100)}</dd>
        </div>
        <div className="flex flex-col">
          <dt className="text-muted-fg text-xs">{t("bots.stats.cost")}</dt>
          <dd className="font-medium tabular-nums">{stats.averageCost == null ? "—" : money(stats.averageCost)}</dd>
        </div>
      </dl>
      <p className="text-muted-fg text-xs">
        {origins.map((origin) => t(`bots.stats.origin.${origin}`, { count: stats.origins[origin] })).join(" · ")}
      </p>
      <p className="text-muted-fg text-xs">{t("bots.stats.window", { count: stats.runs })}</p>
    </div>
  );
}

function Block({ title, action, children }: { title: string; action?: ReactNode; children: ReactNode }) {
  return (
    <section className="border-line flex flex-col gap-2 rounded-lg border p-4">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-sm font-semibold">{title}</h2>
        {action}
      </div>
      {children}
    </section>
  );
}

/** `onRequests`: o bot revisa documentação, e as análises de PR ficam em Pedidos de PR, não aqui. */
function Runs({ botId, onRequests }: { botId: string; onRequests?: () => void }) {
  const { t } = useTranslation();
  const runs = useBotRuns(botId);
  const list = runs.data ?? [];
  if (runs.isError) return <p role="alert" className="text-failed text-sm">{runs.error.message}</p>;
  if (runs.isPending) return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("docbot.loading")}</p>;
  if (list.length === 0 && onRequests) {
    return (
      <div className="flex flex-col items-start gap-2">
        <p className="text-muted-fg text-sm">{t("bots.runs.docsEmpty")}</p>
        <Button onClick={onRequests}>{t("bots.runs.openRequests")}</Button>
      </div>
    );
  }
  if (list.length === 0) return <p className="text-muted-fg text-sm">{t("bots.runs.empty")}</p>;
  return (
    <ul aria-label={t("bots.tab.runs")} className="border-line divide-line flex flex-col divide-y rounded-lg border">
      {list.map((task) => <RunRow key={task.id} task={task} />)}
    </ul>
  );
}

function History({ botId }: { botId: string }) {
  const { t, i18n } = useTranslation();
  const events = useBotEvents(botId, null);
  const detailed = showsEventText(i18n.language);
  const list = events.data ?? [];
  if (events.isError) return <p role="alert" className="text-failed text-sm">{events.error.message}</p>;
  if (events.isPending) return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("docbot.loading")}</p>;
  if (list.length === 0) return <p className="text-muted-fg text-sm">{t("docbot.report.noHistory")}</p>;
  return (
    <ol aria-label={t("bots.tab.history")} className="flex flex-col gap-1 text-sm">
      {list.map((event) => (
        <li key={event.id} className="flex flex-wrap gap-x-3">
          <span className="text-muted-fg text-xs tabular-nums" title={dateTime(event.at)}>{relative(event.at, Date.now())}</span>
          <span className={detailed ? "text-muted-fg" : undefined}>{t(`docbot.event.${event.kind}`)}</span>
          {detailed && <span className="break-words">{event.text}</span>}
        </li>
      ))}
    </ol>
  );
}

function RequestsTab({ botId, requestId, onOpen }: { botId: string; requestId: string | undefined; onOpen: (id: string) => void }) {
  const { t } = useTranslation();
  const requests = useBotRequests(botId);
  const list = requests.data ?? [];
  return (
    <div className="grid min-h-0 gap-4 lg:grid-cols-[minmax(16rem,22rem)_minmax(0,1fr)]">
      <div className="flex min-w-0 flex-col gap-2">
        {requests.isError ? (
          <p role="alert" className="text-failed text-sm">{requests.error.message}</p>
        ) : requests.isPending ? (
          <p role="status" className="av-shimmer text-muted-fg text-sm">{t("docbot.loading")}</p>
        ) : list.length === 0 ? (
          <p className="text-muted-fg text-sm">{t("bots.requests.empty")}</p>
        ) : (
          <ul aria-label={t("bots.tab.requests")} className="border-line divide-line flex flex-col divide-y rounded-lg border">
            {list.map((request) => (
              <RequestRow key={request.id} request={request} selected={request.id === requestId} onOpen={() => onOpen(request.id)} />
            ))}
          </ul>
        )}
      </div>
      <div className="min-w-0">
        {requestId ? <RequestReport key={requestId} requestId={requestId} /> : (
          list.length > 0 && <p className="text-muted-fg text-sm">{t("docbot.screen.pickRequest")}</p>
        )}
      </div>
    </div>
  );
}

function RequestRow({ request, selected, onOpen }: { request: DocRequest; selected: boolean; onOpen: () => void }) {
  const label = pullLabel(request.pull);
  return (
    <li>
      <button
        type="button"
        aria-current={selected ? "true" : undefined}
        aria-label={label}
        onClick={onOpen}
        className={cx(
          "flex w-full flex-col gap-1 px-3 py-2 text-left outline-none hover:bg-muted focus-visible:outline-2 focus-visible:outline-primary",
          selected && "bg-primary/5",
        )}
      >
        <span className="flex flex-wrap items-center gap-x-2 gap-y-0.5">
          <span className="font-mono text-sm font-medium">{label}</span>
          <RequestStateBadge state={request.state} />
        </span>
        {request.title && <span className="truncate text-xs" title={request.title}>{request.title}</span>}
        <span className="text-muted-fg flex flex-wrap items-center gap-x-2 text-xs tabular-nums">
          <VerdictBadge verdict={request.verdict} />
          {request.head_sha && <code className="font-mono">@{shortSha(request.head_sha)}</code>}
          <span title={dateTime(request.updated_at)}>{relative(request.updated_at, Date.now())}</span>
        </span>
      </button>
    </li>
  );
}
