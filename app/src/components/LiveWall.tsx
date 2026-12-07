import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { ActivityIcon, AlertTriangleIcon, BrainIcon, CheckCircle2Icon, ChevronDownIcon, ChevronRightIcon, ExternalLinkIcon, HourglassIcon, WrenchIcon, Maximize2Icon, Minimize2Icon, RadioIcon, RotateCwIcon, ScrollTextIcon, SendIcon, ServerIcon, SquareIcon } from "lucide-react";
import { AGENT_LABEL, isSettled, succeeded, type ActiveSession, type Project, type Service, type ServiceUsage, type Task } from "@/api";
import { useProjects, useTaskActivity, useTasks } from "@/lib/daemon";
import { openExternal } from "@/lib/links";
import { activityItems, byStart, liveLines, minutesSince, type LiveLine } from "@/lib/live";
import { logPatterns } from "@/lib/log-format";
import { useServiceTail, type TailEntry } from "@/lib/service-live";
import {
  SERVICE_DOT,
  hasProcess,
  portUrl,
  selectService,
  serviceControls,
  usePendingServiceActions,
  useServiceAction,
  useServiceProfiles,
  useResourceUsage,
  useServices,
  usageParts,
} from "@/lib/services";
import { useActiveSessions } from "@/lib/sessions";
import { backgroundCount } from "@/lib/sidebar-sessions";
import { toolWindows } from "@/lib/tool-windows";
import { useUserSettings } from "@/lib/settings-context";
import { isRunning, useJobs } from "@/lib/jobs";
import { JobItem } from "./JobItem";
import { runCommand } from "@/lib/commands";
import { basename, duration, elapsed, relative, shortId } from "@/lib/format";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { taskTitle } from "@/lib/task-actions";
import { cx } from "@/lib/cx";
import { useFlip } from "@/lib/use-flip";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { AgentChip, StatusBadge } from "./StatusBadge";
import { TaskFace, TaskMark } from "./TaskFace";
import { TaskWorkChip } from "./WorkTrail";
import { CardNarration, NarratorButton, NarratorFeed, useLiveNarration } from "./LiveNarrator";
import { waitText } from "./WaitReason";
import { StallBadge } from "./StallBadge";
import { QuestionBadge } from "./QuestionBadge";

/** Uma subtarefa que terminou segue na faixa da tarefa mãe por este tempo. */
const SUBTASK_LINGER_MS = 5 * 60_000;
/** Quantos pontos a faixa de ajudantes mostra recolhida. */
const HELPER_DOTS = 8;
/** Quantas tarefas terminadas o mural vazio lista. */
const RECENT_LIMIT = 5;
/** Até este número de cartões numa seção, eles ficam mais altos para ocupar a tela. */
const ROOMY_MAX = 3;
const CARD = "border-line flex min-w-0 flex-col rounded-lg border";
const GRID = "grid gap-3 [grid-template-columns:repeat(auto-fit,minmax(min(100%,22rem),1fr))]";
// Log precisa de largura: os cartões de serviço são mais largos que os de tarefa.
const SERVICE_GRID = "grid gap-3 [grid-template-columns:repeat(auto-fit,minmax(min(100%,34rem),1fr))]";
const cardButton = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";

/** Altura do cartão: a tela toda no foco, mais alto com poucos cartões, compacto na grade cheia. */
const cardSize = (focused: boolean, roomy: boolean) =>
  focused ? "h-full min-h-0" : roomy ? "h-[min(30rem,62vh)]" : "h-72";

interface CardFrame {
  /** O cartão ocupa a tela inteira (modo foco). */
  focused: boolean;
  /** Poucos cartões na seção: mais altura para cada um. */
  roomy: boolean;
  onFocus: () => void;
}

/**
 * Mural: serviços com processo no daemon (fim do log pelo WebSocket de cada um) numa faixa própria,
 * e abaixo as tarefas ativas (atividade pelo WebSocket) e as sessões locais das CLIs mexidas há
 * pouco (relidas a cada 30 s). Os ajudantes de cada cartão (subagents de uma sessão, subtarefas de
 * uma tarefa) ficam numa faixa dentro dele, e não como cartões soltos. Com poucos cartões eles
 * crescem para ocupar a tela; o modo foco mostra um só, na área inteira, até sair (botão ou Esc),
 * com os ajudantes numa coluna ao lado.
 */
export function LiveWall() {
  const { t } = useTranslation();
  // Cartões que entram, saem e mudam de lugar conforme tarefas, sessões e serviços começam e terminam.
  const flipServices = useFlip<HTMLUListElement>();
  const flipAgents = useFlip<HTMLUListElement>();
  const tasks = useTasks().data ?? [];
  const minutes = Number(useUserSettings().liveSessionMinutes);
  const sessionsQuery = useActiveSessions(minutes);
  // A sessão de uma tarefa do av já está no mural como a própria tarefa. O daemon manda da mais ativa para
  // a menos; aqui a ordem é a do início, para o cartão não trocar de lugar a cada linha de log.
  const sessions = (sessionsQuery.data ?? []).filter((session) => !session.task_id).sort(byStart);
  // As subtarefas aparecem na faixa da tarefa mãe; ligado, ganham também um cartão próprio.
  const [subtaskCards, setSubtaskCards] = usePersistentState("av.live.subtaskCards", false);
  const running = tasks.filter((task) => !isSettled(task.status));
  const onWall = (id: string | null | undefined) => !!id && running.some((task) => task.id === id);
  // Sem a mãe no mural (já terminou), a subtarefa não tem onde aparecer: vira cartão.
  const active = running.filter((task) => subtaskCards || !onWall(task.parent_id));
  const hasSubtasks = running.some((task) => onWall(task.parent_id));
  const subtasksOf = (parent: Task) =>
    tasks.filter(
      (task) =>
        task.parent_id === parent.id &&
        (!isSettled(task.status) || (!!task.finished_at && Date.now() - Date.parse(task.finished_at) < SUBTASK_LINGER_MS)),
    );
  const projects = useProjects().data ?? [];
  const services = (useServices().data ?? [])
    .filter((service) => hasProcess(service.status))
    .sort((a, b) => (a.started_at ?? "").localeCompare(b.started_at ?? ""));
  const { serviceUsage: showUsage, liveJobs } = useUserSettings();
  const jobs = (useJobs().data ?? []).filter(isRunning);
  const jobStrip = liveJobs ? jobs : [];
  const usage = useResourceUsage(showUsage && services.length > 0).data;
  const profiles = useServiceProfiles().data;
  // Estável entre renders: trocar de padrões faz o cartão reler o log.
  const patterns = useMemo(() => logPatterns(profiles).lines, [profiles]);
  const busy = running.length > 0 || sessions.length > 0 || services.length > 0 || jobStrip.length > 0;
  const narration = useLiveNarration();
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    if (!busy) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [busy]);

  // As subtarefas sem cartão próprio falam no cartão da mãe.
  const narrationKeys = (task: Task) => [
    `task:${task.id}`,
    ...subtasksOf(task).filter((sub) => !active.some((a) => a.id === sub.id)).map((sub) => `task:${sub.id}`),
  ];
  const cards: { key: string; kind: "service" | "agent"; narration?: string[]; render: (frame: CardFrame) => ReactNode }[] = [
    ...services.map((service) => ({
      key: `service:${service.id}`,
      kind: "service" as const,
      render: (frame: CardFrame) => (
        <ServiceCard
          key={service.id}
          service={service}
          usage={showUsage ? usage?.services[service.id] : undefined}
          project={projects.find((p) => p.id === service.project_id)}
          patterns={patterns}
          now={now}
          {...frame}
        />
      ),
    })),
    ...active.map((task) => ({
      key: `task:${task.id}`,
      kind: "agent" as const,
      narration: narrationKeys(task),
      render: (frame: CardFrame) => (
        <LiveCard key={task.id} task={task} subtasks={subtasksOf(task)} narration={narrationKeys(task)} now={now} {...frame} />
      ),
    })),
    ...sessions.map((session) => ({
      key: `session:${session.agent}:${session.id}`,
      kind: "agent" as const,
      narration: [`session:${session.agent}:${session.id}`],
      render: (frame: CardFrame) => <SessionCard key={`${session.agent}:${session.id}`} session={session} now={now} {...frame} />,
    })),
  ];
  const [collapsed, setCollapsed] = usePersistentState<{ services?: boolean; agents?: boolean; jobs?: boolean }>("av.live.collapsed", {});
  const toggle = (section: "services" | "agents" | "jobs") => setCollapsed((all) => ({ ...all, [section]: !all[section] }));
  const [focusKey, setFocusKey] = useState<string | null>(null);
  // O cartão em foco pode sumir (tarefa terminou, serviço parou): o mural volta sozinho.
  const focused = cards.find((card) => card.key === focusKey);
  const serviceCards = cards.filter((card) => card.kind === "service");
  const agentCards = cards.filter((card) => card.kind === "agent");
  const frame = (card: { key: string }, count: number): CardFrame => ({
    focused: false,
    roomy: count <= ROOMY_MAX,
    onFocus: () => setFocusKey(card.key),
  });
  const leaveOnEscape = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || !focused) return;
    event.stopPropagation();
    setFocusKey(null);
  };

  return (
    <section
      className={cx("flex min-h-0 flex-col gap-4 px-4 py-6 md:px-8", focused ? "h-full overflow-hidden" : "overflow-y-auto")}
      onKeyDown={leaveOnEscape}
    >
      <header className="flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0">
          <h1 className="flex items-center gap-2 text-xl font-semibold">
            <RadioIcon aria-hidden className="text-running size-5" /> {t("live.title")}
          </h1>
          <p className="text-muted-fg text-sm">{t("live.hint", { count: minutes })}</p>
        </div>
        <div className="flex flex-wrap items-center gap-3">
          {hasSubtasks && !focused && (
            <label className="flex items-center gap-2 text-sm">
              <Switch checked={subtaskCards} onCheckedChange={setSubtaskCards} aria-label={t("live.subtaskCards")}>
                <SwitchThumb />
              </Switch>
              {t("live.subtaskCards")}
            </label>
          )}
          <NarratorButton state={narration} />
        </div>
      </header>
      <NarratorFeed state={narration} placed={new Set(cards.flatMap((card) => card.narration ?? []))} />
      {sessionsQuery.isError && <p role="alert" className="text-failed text-sm">{t("live.sessionsError")}</p>}
      {!busy ? (
        !sessionsQuery.isPending && <LiveEmpty tasks={tasks} />
      ) : focused ? (
        <ul aria-label={t("live.title")} className="grid min-h-0 flex-1 grid-cols-1 grid-rows-1">
          {focused.render({ focused: true, roomy: false, onFocus: () => setFocusKey(null) })}
        </ul>
      ) : (
        <>
          {jobStrip.length > 0 && (
            <section aria-labelledby="live-jobs" className="flex flex-col gap-2">
              <SectionTitle id="live-jobs" open={!collapsed.jobs} onToggle={() => toggle("jobs")}>
                <ActivityIcon aria-hidden className="size-3.5" /> {t("live.jobs", { count: jobStrip.length })}
              </SectionTitle>
              {!collapsed.jobs && (
                <ul aria-labelledby="live-jobs" className="grid grid-cols-[repeat(auto-fill,minmax(18rem,1fr))] gap-2">
                  {jobStrip.map((job) => <JobItem key={job.id} job={job} className="border-line rounded-lg border" />)}
                </ul>
              )}
            </section>
          )}
          {serviceCards.length > 0 && (
            <section aria-labelledby="live-services" className="flex flex-col gap-2">
              <SectionTitle id="live-services" open={!collapsed.services} onToggle={() => toggle("services")}>
                <ServerIcon aria-hidden className="size-3.5" /> {t("live.services", { count: serviceCards.length })}
              </SectionTitle>
              {!collapsed.services && (
                <ul ref={flipServices} aria-labelledby="live-services" className={SERVICE_GRID}>
                  {serviceCards.map((card) => card.render(frame(card, serviceCards.length)))}
                </ul>
              )}
            </section>
          )}
          {agentCards.length > 0 && (
            <section aria-labelledby="live-agents" className="flex flex-col gap-2">
              {/* Só há o que separar (e recolher) quando as duas faixas aparecem. */}
              {serviceCards.length > 0 && (
                <SectionTitle id="live-agents" open={!collapsed.agents} onToggle={() => toggle("agents")}>
                  {t("live.agents", { count: agentCards.length })}
                </SectionTitle>
              )}
              {(serviceCards.length === 0 || !collapsed.agents) && (
                <ul ref={flipAgents} aria-label={t("live.title")} className={GRID}>
                  {agentCards.map((card) => card.render(frame(card, agentCards.length)))}
                </ul>
              )}
            </section>
          )}
        </>
      )}
    </section>
  );
}

/** Título de uma faixa do mural; clicar recolhe ou mostra os cartões dela. */
function SectionTitle({ id, open, onToggle, children }: { id: string; open: boolean; onToggle: () => void; children: ReactNode }) {
  const Chevron = open ? ChevronDownIcon : ChevronRightIcon;
  return (
    <h2 id={id} className="text-muted-fg text-xs font-medium">
      <button type="button" aria-expanded={open} onClick={onToggle} className="hover:text-fg flex items-center gap-1.5">
        <Chevron aria-hidden className="size-3.5" /> {children}
      </button>
    </h2>
  );
}

/** O botão que põe o cartão na tela inteira, ou o devolve ao mural. */
function FocusButton({ name, focused, onFocus }: { name: string; focused: boolean; onFocus: () => void }) {
  const { t } = useTranslation();
  const label = focused ? t("live.unfocus") : t("live.focus", { name });
  return (
    <Button className={cardButton} aria-label={label} title={label} aria-pressed={focused} onClick={onFocus}>
      {focused ? <Minimize2Icon aria-hidden className="size-4" /> : <Maximize2Icon aria-hidden className="size-4" />}
    </Button>
  );
}

/**
 * Mantém a lista no fim enquanto o usuário não rola para cima para ler. Rola a própria lista (e não
 * `scrollIntoView`, que também move a página e, nos navegadores novos, devolve uma Promise: devolvida
 * por um efeito, ela quebra a tela ao desmontar).
 */
function useStickToEnd<T extends HTMLElement>(dep: unknown) {
  const ref = useRef<T>(null);
  const stuck = useRef(true);
  useEffect(() => {
    const el = ref.current;
    if (el && stuck.current) el.scrollTop = el.scrollHeight;
  }, [dep]);
  const onScroll = () => {
    const el = ref.current;
    if (el) stuck.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
  };
  return { ref, onScroll };
}

/** Nada rodando: convite para delegar e as últimas tarefas que terminaram. */
function LiveEmpty({ tasks }: { tasks: Task[] }) {
  const { t } = useTranslation();
  const now = Date.now();
  const recent = tasks
    .filter((task) => succeeded(task.status) || task.status === "failed")
    .sort((a, b) => (b.finished_at ?? b.created_at).localeCompare(a.finished_at ?? a.created_at))
    .slice(0, RECENT_LIMIT);
  return (
    <div className="flex flex-col items-center gap-6 py-10">
      <div className="flex max-w-md flex-col items-center gap-3 text-center">
        <span className="bg-muted text-muted-fg flex size-12 items-center justify-center rounded-pill">
          <RadioIcon aria-hidden className="size-6" />
        </span>
        <h2 className="text-base font-semibold">{t("live.emptyTitle")}</h2>
        <p className="text-muted-fg text-sm">{t("live.emptyText")}</p>
        <Button className="bg-primary text-primary-fg border-primary" onClick={() => runCommand("delegate")}>
          <SendIcon aria-hidden className="size-4" /> {t("live.delegate")}
        </Button>
      </div>
      {recent.length > 0 && (
        <section aria-labelledby="live-recent" className="flex w-full max-w-2xl flex-col gap-2">
          <h3 id="live-recent" className="text-muted-fg text-xs font-medium">{t("live.recent")}</h3>
          <ul aria-labelledby="live-recent" className="border-line divide-line flex flex-col divide-y rounded-lg border">
            {recent.map((task) => (
              <li key={task.id}>
                <Link
                  to="/tasks/$taskId"
                  params={{ taskId: task.id }}
                  className="hover:bg-muted flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2 text-sm no-underline"
                >
                  <StatusBadge status={task.status} />
                  <TaskMark task={task} />
                  <AgentChip agent={task.agent} />
                  <span className="min-w-0 flex-1 truncate">{taskTitle(task)}</span>
                  <time dateTime={task.finished_at ?? task.created_at} className="text-muted-fg shrink-0 text-xs tabular-nums">
                    {relative(task.finished_at ?? task.created_at, now)}
                  </time>
                </Link>
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}

/** Selo que separa as tarefas do av das sessões abertas direto na CLI. */
function SourceBadge({ session }: { session?: boolean }) {
  const { t } = useTranslation();
  return (
    <span className="border-line text-muted-fg rounded-pill border px-2 py-px text-xs whitespace-nowrap">
      {session ? t("live.badgeSession") : t("live.badgeTask")}
    </span>
  );
}

const LEVEL_CLASS: Record<NonNullable<TailEntry["level"]>, string> = {
  error: "text-failed font-medium",
  warn: "text-cancelled font-medium",
  info: "text-muted-fg",
  debug: "text-muted-fg opacity-70",
};

/** Uma entrada do log numa linha: nível, logger e mensagem; o stack trace vira um resumo embaixo. */
function LogEntry({ entry, wrap }: { entry: TailEntry; wrap: boolean }) {
  const { t } = useTranslation();
  const tone = entry.level === "error" ? "text-failed" : undefined;
  const text = wrap ? "break-words whitespace-pre-wrap" : "truncate";
  return (
    <li className="grid grid-cols-[3.25rem_minmax(0,9rem)_minmax(0,1fr)] gap-x-2">
      {entry.label ? (
        <>
          <span className={entry.level ? LEVEL_CLASS[entry.level] : "text-muted-fg"}>{entry.label}</span>
          <span className="text-muted-fg truncate" title={entry.logger}>{entry.logger}</span>
          <span className={cx(text, tone)} title={wrap ? undefined : entry.message}>{entry.message}</span>
        </>
      ) : (
        <span className={cx("col-span-3", text)} title={wrap ? undefined : entry.message}>{entry.message}</span>
      )}
      {entry.extra > 0 && (
        <span className={cx("text-muted-fg col-span-2 col-start-2 flex min-w-0 gap-2", entry.level === "error" && "text-failed/80")}>
          <span className={text} title={wrap ? undefined : entry.detail}>{entry.detail}</span>
          {entry.extra > 1 && <span className="shrink-0">{t("live.moreLines", { count: entry.extra - 1 })}</span>}
        </span>
      )}
    </li>
  );
}

/** Um serviço com processo no daemon: estado, fim do log ao vivo e os controles de parar e reiniciar. */
function ServiceCard({
  service,
  usage,
  project,
  patterns,
  now,
  focused,
  roomy,
  onFocus,
}: { service: Service; usage?: ServiceUsage; project?: Project; patterns: readonly RegExp[]; now: number } & CardFrame) {
  const { t } = useTranslation();
  const resources = usageParts(t, usage);
  const entries = useServiceTail(service, patterns);
  const action = useServiceAction();
  const pending = usePendingServiceActions()[service.id];
  const controls = serviceControls(service.status);
  const started = service.started_at ? Date.parse(service.started_at) : NaN;
  const last = entries.at(-1);
  const list = useStickToEnd<HTMLOListElement>(`${last?.n}:${last?.extra}:${focused}`);
  const openLog = () => {
    selectService(service.id);
    toolWindows.show("services", { focus: true });
  };
  return (
    <li aria-label={service.name} data-flip-id={`service:${service.id}`} className={cx(CARD, cardSize(focused, roomy))}>
      <div className="border-line flex flex-col gap-1 border-b px-3 py-2">
        <div className="flex items-center gap-2">
          <ServerIcon role="img" aria-label={t("live.badgeService")} className="text-muted-fg size-4 shrink-0" />
          <span className="min-w-0 flex-1 truncate text-sm font-medium" title={service.name}>{service.name}</span>
          <span className="flex shrink-0">
            <Button
              className={cardButton}
              aria-label={t("live.serviceLog", { name: service.name })}
              title={t("live.serviceLog", { name: service.name })}
              onClick={openLog}
            >
              <ScrollTextIcon aria-hidden className="size-4" />
            </Button>
            <Button
              className={cardButton}
              aria-label={t("services.restartNamed", { name: service.name })}
              title={t("services.restart")}
              disabled={!controls.restart || !!pending}
              onClick={() => action.mutate({ id: service.id, action: "restart" })}
            >
              <RotateCwIcon aria-hidden className="size-4" />
            </Button>
            <Button
              className={cardButton}
              aria-label={t("services.stopNamed", { name: service.name })}
              title={t("services.stop")}
              disabled={!controls.stop || !!pending}
              onClick={() => action.mutate({ id: service.id, action: "stop" })}
            >
              <SquareIcon aria-hidden className="size-4" />
            </Button>
            <FocusButton name={service.name} focused={focused} onFocus={onFocus} />
          </span>
        </div>
        <div className="text-muted-fg flex flex-wrap items-center gap-x-3 gap-y-0.5 text-xs tabular-nums">
          <span className="text-fg flex items-center gap-1.5">
            <span aria-hidden className={cx("size-2 shrink-0 rounded-pill", SERVICE_DOT[service.status])} />
            {t(`services.status.${service.status}`)}
          </span>
          {service.port != null && (
            <button
              type="button"
              className="hover:text-fg flex shrink-0 items-center gap-1 font-mono underline-offset-2 hover:underline"
              aria-label={t("services.openPort", { port: service.port })}
              onClick={() => void openExternal(portUrl(service.port!))}
            >
              :{service.port} <ExternalLinkIcon aria-hidden className="size-3" />
            </button>
          )}
          {Number.isFinite(started) && <span>{t("services.uptime", { duration: elapsed(now - started) })}</span>}
          {resources.length > 0 && <span title={t("services.usage")}>{resources.join(" · ")}</span>}
          {service.pid != null && <span>{t("services.pid", { pid: service.pid })}</span>}
          {project && <span className="min-w-0 truncate" title={project.path}>{project.name}</span>}
        </div>
      </div>
      {action.isError && <p role="alert" className="text-failed px-3 pt-2 text-xs">{action.error.message}</p>}
      <ol
        ref={list.ref}
        onScroll={list.onScroll}
        tabIndex={0}
        aria-label={t("live.serviceLines")}
        className="min-h-0 flex-1 overflow-y-auto px-3 py-2 font-mono text-xs leading-5"
      >
        {entries.length === 0 && <li className="text-muted-fg font-sans">{t("live.serviceNoLines")}</li>}
        {entries.map((entry) => <LogEntry key={entry.n} entry={entry} wrap={focused} />)}
      </ol>
    </li>
  );
}

type HelperState = "active" | "idle" | "done" | "failed";

const HELPER_DOT: Record<HelperState, string> = {
  active: "bg-running motion-safe:animate-pulse",
  idle: "border-muted-fg border",
  done: "border-completed border",
  failed: "bg-failed",
};

/** O ponto do estado de um ajudante: cheio enquanto trabalha, vazado depois. */
function HelperDot({ state }: { state: HelperState }) {
  const { t } = useTranslation();
  return (
    <span
      role="img"
      aria-label={t(`live.helper.${state}`)}
      title={t(`live.helper.${state}`)}
      className={cx("size-2 shrink-0 rounded-pill", HELPER_DOT[state])}
    />
  );
}

/**
 * A faixa de ajudantes de um cartão (subagents de uma sessão ou subtarefas de uma tarefa): aberta (o
 * padrão), uma linha para cada um; recolhida, só a contagem e um ponto por ajudante.
 */
function HelperStrip({ label, states, children }: { label: string; states: HelperState[]; children: ReactNode }) {
  // Aberta por padrão: o que os ajudantes estão fazendo é o que se veio ver.
  const [open, setOpen] = useState(true);
  const flip = useFlip<HTMLUListElement>();
  const Chevron = open ? ChevronDownIcon : ChevronRightIcon;
  return (
    <div className="border-line border-b text-xs">
      <button
        type="button"
        aria-expanded={open}
        aria-label={label}
        onClick={() => setOpen(!open)}
        className="text-muted-fg hover:text-fg flex w-full items-center gap-2 px-3 py-1.5 text-left"
      >
        <Chevron aria-hidden className="size-3.5 shrink-0" />
        <span className="font-medium">{label}</span>
        <span aria-hidden className="flex items-center gap-1">
          {states.slice(0, HELPER_DOTS).map((state, i) => (
            <span key={i} className={cx("size-2 rounded-pill", HELPER_DOT[state])} />
          ))}
          {states.length > HELPER_DOTS && <span>+{states.length - HELPER_DOTS}</span>}
        </span>
      </button>
      {open && <ul ref={flip} aria-label={label} className="max-h-32 overflow-y-auto pb-1.5">{children}</ul>}
    </div>
  );
}

/** Um ajudante na faixa: estado, de quem é, a última coisa que fez e o tempo. */
function HelperRow({ flipId, state, meta, title, last, time, face, children }: {
  /** Identidade do ajudante para a animação da faixa (`useFlip`). */
  flipId: string;
  /** O rosto do ajudante (`TaskFace`), depois do ponto de estado. */
  face?: ReactNode;
  state: HelperState;
  meta?: string | null;
  title: string;
  last?: string;
  time: string;
  /** O link para a tela do ajudante, em volta do título. */
  children: (title: ReactNode) => ReactNode;
}) {
  return (
    <li aria-label={title} data-flip-id={flipId} className={cx("flex min-w-0 items-center gap-2 px-3 py-0.5", state !== "active" && "text-muted-fg")}>
      <HelperDot state={state} />
      {face}
      {children(<span className="truncate font-medium" title={title}>{title}</span>)}
      <span className="text-muted-fg min-w-0 flex-1 truncate" title={last}>{last}</span>
      {meta && <span className="text-muted-fg hidden shrink-0 font-mono sm:inline">{meta}</span>}
      <span className="text-muted-fg shrink-0 tabular-nums">{time}</span>
    </li>
  );
}

/** Um ajudante no modo foco: o cabeçalho dele e as próprias últimas linhas. */
function HelperPanel({ flipId, state, meta, title, time, lines, empty, face, children }: {
  flipId: string;
  face?: ReactNode;
  state: HelperState;
  meta?: string | null;
  title: string;
  time: string;
  lines: (Pick<LiveLine, "kind" | "text"> & { seq?: number; at?: string | null })[];
  empty: string;
  children: (title: ReactNode) => ReactNode;
}) {
  return (
    <li aria-label={title} data-flip-id={flipId} className="border-line flex flex-col rounded-md border">
      <div className="border-line flex min-w-0 items-center gap-2 border-b px-2.5 py-1.5 text-xs">
        <HelperDot state={state} />
        {face}
        {children(<span className="truncate font-medium" title={title}>{title}</span>)}
        <span className="flex-1" />
        {meta && <span className="text-muted-fg shrink-0 font-mono">{meta}</span>}
        <span className="text-muted-fg shrink-0 tabular-nums">{time}</span>
      </div>
      <ol className="space-y-1 px-2.5 py-1.5 text-xs">
        {lines.length === 0 && <li className="text-muted-fg">{empty}</li>}
        <ActivityList lines={lines} />
      </ol>
    </li>
  );
}

/** A coluna de ajudantes do modo foco, ao lado da atividade do cartão. */
function HelperColumn({ label, children }: { label: string; children: ReactNode }) {
  const flip = useFlip<HTMLUListElement>();
  return (
    <aside aria-label={label} className="border-line flex min-h-0 flex-col gap-2 overflow-y-auto border-t p-3 md:border-s md:border-t-0">
      <h3 className="text-muted-fg text-xs font-medium">{label}</h3>
      <ul ref={flip} className="flex flex-col gap-2">{children}</ul>
    </aside>
  );
}

/** Com ajudantes, o corpo do cartão em foco se divide: a atividade e a coluna deles. */
const focusBody = (split: boolean) =>
  cx(
    "grid min-h-0 flex-1",
    split ? "grid-rows-[minmax(0,3fr)_minmax(0,2fr)] md:grid-cols-[minmax(0,3fr)_minmax(0,2fr)] md:grid-rows-1" : "grid-rows-[minmax(0,1fr)]",
  );

const helperLink = "flex max-w-[45%] min-w-0 shrink-0 no-underline hover:underline";

/** Uma subtarefa como ajudante da tarefa mãe: na faixa (linha) ou no foco (painel com as linhas dela). */
function SubtaskHelper({ task, now, panel }: { task: Task; now: number; panel?: boolean }) {
  const { t } = useTranslation();
  const live = !isSettled(task.status);
  const events = useTaskActivity(task.id, true).data ?? [];
  const lines = liveLines(events, panel ? 12 : 1);
  const state: HelperState = live ? "active" : task.status === "failed" ? "failed" : "done";
  const title = taskTitle(task);
  const link = (label: ReactNode) => (
    <Link to="/tasks/$taskId" params={{ taskId: task.id }} className={helperLink}>{label}</Link>
  );
  const shared = { flipId: task.id, state, title, meta: AGENT_LABEL[task.agent], time: duration(task, now), face: <TaskFace task={task} size="xs" /> };
  return panel ? (
    <HelperPanel {...shared} lines={lines} empty={waitText(task, t) ?? t("live.waiting")}>{link}</HelperPanel>
  ) : (
    <HelperRow {...shared} last={lines.at(-1)?.text ?? (live ? waitText(task, t) ?? "" : "")}>{link}</HelperRow>
  );
}

function SessionCard({ session, now, focused, roomy, onFocus }: { session: ActiveSession; now: number } & CardFrame) {
  const { t } = useTranslation();
  const idle = minutesSince(session.last_event_at, now);
  const title = session.title || t("session.untitled");
  const { liveCardLines } = useUserSettings();
  const recent = session.recent ?? [];
  // Fora do foco, só as últimas; no foco, tudo o que o daemon mandou.
  const lines = focused ? recent : recent.slice(-Number(liveCardLines));
  const started = session.started_at ? Date.parse(session.started_at) : NaN;
  // Pela última linha, e não só pela quantidade: no teto, a quantidade não muda mais e a lista pararia de rolar.
  const list = useStickToEnd<HTMLOListElement>(`${recent.length}:${lines.at(-1)?.text}:${focused}`);
  // Subagentes também na ordem do início, e não da última atividade.
  const children = [...(session.children ?? [])].sort(byStart).map((child) => {
    const childIdle = minutesSince(child.last_event_at, now);
    return {
      key: child.id,
      state: (childIdle < 1 ? "active" : "idle") as HelperState,
      title: child.title || t("session.untitled"),
      meta: child.model,
      time: childIdle < 1 ? t("live.justNow") : t("live.minutesAgo", { count: childIdle }),
      lines: child.recent ?? [],
      link: (label: ReactNode) => (
        <Link to="/sessions/$agent/$sessionId" params={{ agent: session.agent, sessionId: child.id }} className={helperLink}>
          {label}
        </Link>
      ),
    };
  });
  const helpersLabel = t("live.subagents", { count: children.length });
  return (
    <li aria-label={title} data-flip-id={`session:${session.agent}:${session.id}`} className={cx(CARD, cardSize(focused, roomy))}>
      <div className="border-line flex items-center gap-1 border-b pe-1.5">
        <Link
          to="/sessions/$agent/$sessionId"
          params={{ agent: session.agent, sessionId: session.id }}
          className="hover:bg-muted flex min-w-0 flex-1 flex-wrap items-center gap-2 px-3 py-2 no-underline"
        >
          <AgentChip agent={session.agent} />
          <span className="min-w-0 flex-1 truncate text-sm font-medium">{title}</span>
          <SourceBadge session />
          {session.phase === "background" && (
            <span
              title={t("live.sessionBackgroundHint", { count: backgroundCount(session) })}
              className="text-running inline-flex items-center gap-1 text-xs"
            >
              <HourglassIcon aria-hidden className="size-3" />
              <span aria-hidden>{t("live.sessionPhase.background", { count: backgroundCount(session) })}</span>
              <span className="sr-only">{t("live.sessionBackgroundHint", { count: backgroundCount(session) })}</span>
            </span>
          )}
          {session.phase && session.phase !== "background" && (
            <span className={session.phase === "running" ? "text-running text-xs" : "text-muted-fg text-xs"}>
              {t(`live.sessionPhase.${session.phase}`)}
            </span>
          )}
          {!session.phase && idle < 1 && (
            <span
              role="img"
              aria-label={t("live.activeNow")}
              title={t("live.activeNow")}
              className="bg-running size-2 shrink-0 animate-pulse rounded-pill motion-reduce:animate-none"
            />
          )}
        </Link>
        <FocusButton name={title} focused={focused} onFocus={onFocus} />
      </div>
      <CardNarration keys={[`session:${session.agent}:${session.id}`]} />
      {children.length > 0 && !focused && (
        <HelperStrip label={helpersLabel} states={children.map((c) => c.state)}>
          {children.map(({ key, lines: childLines, link, ...row }) => (
            <HelperRow key={key} flipId={key} {...row} last={childLines.at(-1)?.text}>{link}</HelperRow>
          ))}
        </HelperStrip>
      )}
      <div className={focusBody(focused && children.length > 0)}>
        <ol
          ref={list.ref}
          onScroll={list.onScroll}
          aria-label={t("live.activity")}
          className="min-h-0 space-y-2 overflow-y-auto px-3 py-2 text-xs"
        >
          {lines.length === 0 && <li className="text-muted-fg">{t("live.noLines")}</li>}
          <ActivityList lines={lines} />
        </ol>
        {focused && children.length > 0 && (
          <HelperColumn label={helpersLabel}>
            {children.map(({ key, link, ...panel }) => (
              <HelperPanel key={key} flipId={key} {...panel} empty={t("live.noLines")}>{link}</HelperPanel>
            ))}
          </HelperColumn>
        )}
      </div>
      <div className="border-line text-muted-fg flex flex-wrap justify-between gap-x-3 border-t px-3 py-1.5 text-xs tabular-nums">
        <span className="flex min-w-0 gap-2">
          {session.cwd && <span className="truncate font-mono" title={session.cwd}>{basename(session.cwd)}</span>}
          {session.model && <span className="truncate font-mono">{session.model}</span>}
        </span>
        <span className="flex shrink-0 gap-2">
          {session.phase !== "ended" && Number.isFinite(started) && <span>{t("live.openFor", { duration: elapsed(now - started) })}</span>}
          <time dateTime={session.last_event_at}>{idle < 1 ? t("live.justNow") : t("live.minutesAgo", { count: idle })}</time>
        </span>
      </div>
    </li>
  );
}

function LiveCard({ task, subtasks, narration, now, focused, roomy, onFocus }: {
  task: Task;
  subtasks: Task[];
  /** Chaves das falas do narrador que vão neste cartão. */
  narration: string[];
  now: number;
} & CardFrame) {
  const { t } = useTranslation();
  const price = costText(taskParts(task), useCostDisplay());
  const { liveCardLines } = useUserSettings();
  const events = useTaskActivity(task.id, true).data ?? [];
  // No foco cabe mais histórico.
  const lines = liveLines(events, focused ? 80 : Number(liveCardLines));
  // Pela última linha: no teto de linhas, a quantidade não muda mais e a lista pararia de rolar.
  const list = useStickToEnd<HTMLOListElement>(`${lines.at(-1)?.seq}:${lines.length}:${focused}`);
  const helpersLabel = t("live.subtaskCount", { count: subtasks.length });
  const stateOf = (sub: Task): HelperState => (!isSettled(sub.status) ? "active" : sub.status === "failed" ? "failed" : "done");
  return (
    <li aria-label={taskTitle(task)} data-flip-id={`task:${task.id}`} className={cx(CARD, cardSize(focused, roomy))}>
      <div className="border-line flex flex-wrap items-center gap-2 border-b px-3 py-2">
        <TaskMark task={task} size="md" status={task.status} />
        <AgentChip agent={task.agent} />
        <Link to="/tasks/$taskId" params={{ taskId: task.id }} className="min-w-0 flex-1 truncate text-sm font-medium no-underline hover:underline">
          {taskTitle(task)}
        </Link>
        <SourceBadge />
        <StatusBadge status={task.status} />
        <StallBadge task={task} />
        <QuestionBadge task={task} />
        <FocusButton name={taskTitle(task)} focused={focused} onFocus={onFocus} />
        <TaskWorkChip task={task} className="basis-full" />
      </div>
      <CardNarration keys={narration} />
      {subtasks.length > 0 && !focused && (
        <HelperStrip label={helpersLabel} states={subtasks.map(stateOf)}>
          {subtasks.map((sub) => <SubtaskHelper key={sub.id} task={sub} now={now} />)}
        </HelperStrip>
      )}
      <div className={focusBody(focused && subtasks.length > 0)}>
        <ol
          ref={list.ref}
          onScroll={list.onScroll}
          aria-label={t("live.activity")}
          className="min-h-0 space-y-2 overflow-y-auto px-3 py-2 text-xs"
        >
          {lines.length === 0 && <li className="text-muted-fg">{waitText(task, t) ?? t("live.waiting")}</li>}
          <ActivityList lines={lines} />
        </ol>
        {focused && subtasks.length > 0 && (
          <HelperColumn label={helpersLabel}>
            {subtasks.map((sub) => <SubtaskHelper key={sub.id} task={sub} now={now} panel />)}
          </HelperColumn>
        )}
      </div>
      <div className="border-line text-muted-fg flex justify-between border-t px-3 py-1.5 text-xs tabular-nums">
        <span className="font-mono">{shortId(task.id)}</span>
        <span>{duration(task, now)}{price ? ` · ${price}` : ""}</span>
      </div>
    </li>
  );
}

type ActivityLine = Pick<LiveLine, "kind" | "text"> & { seq?: number; at?: string | null };

/**
 * A atividade de um cartão: a fala do agent em destaque, os pedidos do usuário num balão e as chamadas de
 * ferramenta seguidas num bloco apagado, uma por linha e cortada, para não se misturarem com a fala.
 */
function ActivityList({ lines }: { lines: ReadonlyArray<ActivityLine> }) {
  const { t } = useTranslation();
  return activityItems(lines).map((item) => {
    if (item.kind === "tools") {
      return (
        <li key={item.key} className="bg-muted/40 flex flex-col gap-0.5 rounded-md px-2 py-1">
          {item.tools.map((tool) => (
            <span key={tool.key} title={tool.line.text} className="av-text-enter text-muted-fg flex min-w-0 items-center gap-1.5 font-mono text-[11px]">
              <WrenchIcon aria-hidden className="size-3 shrink-0" />
              <span className="sr-only">{t("live.kind.tool")}:</span>
              <span className="text-fg/80 shrink-0 font-medium">{tool.name}</span>
              <span className="min-w-0 truncate">{tool.detail}</span>
            </span>
          ))}
        </li>
      );
    }
    const { line } = item;
    const label = <span className="sr-only">{t(`live.kind.${line.kind}`)}:</span>;
    switch (line.kind) {
      case "agent":
        return (
          <li key={item.key} className="av-text-enter border-primary/60 text-fg border-s-2 ps-2 text-[13px] leading-relaxed break-words">
            {label}{line.text}
          </li>
        );
      case "user":
        return (
          <li key={item.key} className="av-text-enter bg-primary/10 text-fg rounded-md px-2 py-1 text-[13px] leading-relaxed break-words">
            <span aria-hidden className="text-muted-fg me-1.5 text-xs font-medium">{t("live.kind.user")}</span>
            {label}{line.text}
          </li>
        );
      case "result":
        return (
          <li key={item.key} className="av-text-enter text-fg flex items-start gap-1.5 text-[13px] leading-relaxed break-words">
            <CheckCircle2Icon aria-hidden className="text-completed mt-1 size-3.5 shrink-0" />
            <span className="min-w-0">{label}{line.text}</span>
          </li>
        );
      case "error":
        return (
          <li key={item.key} className="av-text-enter text-failed flex items-start gap-1.5 break-words">
            <AlertTriangleIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
            <span className="line-clamp-3 min-w-0">{label}{line.text}</span>
          </li>
        );
      default:
        return (
          <li key={item.key} className="av-text-enter text-muted-fg flex items-start gap-1.5 italic">
            <BrainIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
            <span className="line-clamp-2 min-w-0">{label}{line.text}</span>
          </li>
        );
    }
  });
}
