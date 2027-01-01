import { cloneElement, Fragment, lazy, Suspense, useMemo, useRef, useState, type ReactNode } from "react";
import { useQueries } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link, useNavigate } from "@tanstack/react-router";
import { CheckCircle2Icon, ChevronDownIcon, ChevronRightIcon, CircleXIcon, ClockIcon, MessagesSquareIcon, NetworkIcon, RadioIcon, SquareArrowOutUpRightIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { AGENT_LABEL, isSettled, type CliSubagent, type ActiveSession, type Task } from "@/api";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useStickToEnd } from "@/hooks/use-stick-to-end";
import { useNow } from "@/hooks/use-now";
import { attentionTaskKey, attentionTaskStamp, isTaskDismissed } from "@/lib/home-tasks";
import { conversationRoute, isUserChat } from "@/lib/chats";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { cliSubagentsQuery } from "@/lib/cli-subagents";
import { cx } from "@/lib/cx";
import { isRunning, useJobs } from "@/lib/jobs";
import { useChats, useChatSubtasks, useProjects, useRunningActivity, useTaskActivity, useTaskReview, useTasks } from "@/lib/daemon";
import { useDismissedAttention } from "@/lib/dismissed-attention";
import { basename, count, elapsed, relative } from "@/lib/format";
import { panelsAsText } from "@/lib/agent-panel-text";
import { messageLine, nodeKey, receiverKey, senderKey, useCommsTrees } from "@/lib/comms";
import { questionsForUser } from "@/lib/asked-question";
import type { AnswerKind } from "@/lib/attention";
import { foldDone, justFinished, liveAnswers, liveTalks, liveTeams, sessionHelpers, taskHelpers, type LiveHelper, type LiveTeam } from "@/lib/live-board";
import { LIVE_LAYOUT_KEY, openInFlow, type LiveLayout } from "@/lib/live-layout";
import { projectOf } from "@/lib/projects";
import { hasProcess, useResourceUsage, useServices } from "@/lib/services";
import { useActiveSessions } from "@/lib/sessions";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { subtaskWidth } from "@/lib/detail-layout";
import { stalledFor } from "@/lib/stall";
import { taskHeading, taskName } from "@/lib/task-name";
import { useScope } from "@/lib/workspaces";
import { ActionButton } from "@/components/ActionButton";
import { Answers } from "./Answers";
import { DetailsPanel } from "@/components/ConversationDetails";
import { SubtaskPanel } from "@/components/SubtaskPanel";
import { DesktopBadge } from "@/components/DesktopBadge";
import { JobItem } from "@/components/JobItem";
import { Ago, TaskDuration } from "@/components/LiveTime";
import { SessionMenu } from "@/components/menus/SessionMenu";
import { TaskMenu } from "@/components/menus/TaskMenu";
import { NowLine } from "@/components/NowLine";
import { PlainButton } from "@/components/PlainButton";
import { StatusDot } from "@/components/StatusBadge";
import { AgentFace, TaskFace } from "@/components/TaskFace";
import { needsUser, waitText } from "@/components/WaitReason";
import { ActivityList } from "./ActivityList";
import { LiveEmpty } from "./LiveEmpty";
import { ServiceRow } from "./ServiceRow";
import { sessionNow } from "./session-now";

// O React Flow só carrega para quem vê o fluxo.
const LiveCanvas = lazy(() => import("./LiveCanvas"));
const LiveWorld = lazy(() => import("./world/LiveWorld"));

const NO_TASKS: Task[] = [];
const FINISHED_ROWS = 5;

/** Fora do componente: a mesma função deixa a consulta reaproveitar o resultado enquanto nada muda. */
const dataOf = (results: { data?: CliSubagent[] }[]) => results.map((result) => result.data);

/** O link de um subagente: a conversa dele ao lado da conversa da tarefa, ou a sessão dele. */
const helperLink = (helper: LiveHelper) => helper.task
  ? <Link to={conversationRoute(helper.task)} params={{ taskId: helper.task.id }} search={{ subagent: helper.id }} />
  : <Link to="/sessions/$agent/$sessionId" params={{ agent: helper.agent, sessionId: helper.id }} />;

/** O que está aberto ao lado: a conversa de uma tarefa ou o fim de uma sessão do terminal. */
type Opened = { kind: "task" | "session"; id: string } | null;

/**
 * Ao vivo organizado pelo que o usuário precisa fazer: primeiro o que espera por ele, depois quem trabalha, uma linha por
 * agent e a equipe embaixo de quem delegou, e por fim o que acabou agora. Clicar abre a conversa ao lado.
 */
export function LiveBoard() {
  const { t } = useTranslation();
  const scope = useScope();
  const { includes } = scope;
  const navigate = useNavigate();
  const projects = useProjects().data;
  const tasksQuery = useTasks(true, scope.param);
  const { data: board = NO_TASKS } = tasksQuery;
  const { data: chats = NO_TASKS } = useChats(true, scope.param);
  const { data: delegated = NO_TASKS } = useChatSubtasks();
  const now = useNow(10_000);
  const settings = useUserSettings();
  const sessionsQuery = useActiveSessions(Number(settings.liveSessionMinutes));
  const [dismissed, setDismissed] = useDismissedAttention();
  const [opened, setOpened] = useState<Opened>(null);
  const [layout, setLayout] = usePersistentState<LiveLayout>(LIVE_LAYOUT_KEY, "canvas");
  const panels = useRef<HTMLDivElement>(null);
  const [focus, setFocus] = useState<{ id: string; n: number } | null>(null);

  const projectName = (cwd: string | null | undefined) => (cwd ? projectOf(cwd, projects ?? [])?.name ?? basename(cwd) : null);
  const tasks = useMemo(() => {
    const inScope = (task: Task) => includes(projectOf(task.origin_dir ?? task.cwd, projects ?? [])?.id);
    return [...new Map([...board, ...chats.filter(isUserChat), ...delegated.filter(inScope)].map((task) => [task.id, task])).values()];
  }, [board, chats, delegated, projects, includes]);

  const threshold = Number(settings.stallMinutes);
  const activity = useRunningActivity(threshold > 0 && tasks.some((task) => task.status === "running")).data;
  const stalled = (task: Task) => stalledFor(task, activity, threshold, now) != null;

  const answers = liveAnswers(tasks, now).filter(({ task }) => !isTaskDismissed(dismissed, task));
  const teams = useMemo(() => liveTeams(tasks), [tasks]);
  // Quem parou de dar sinal sobe; o resto fica na ordem em que começou, para as linhas não trocarem de lugar.
  const alarm = (team: LiveTeam) => [team.root, ...team.members.map((m) => m.task)].some(stalled);
  const ordered = [...teams].sort((a, b) => Number(alarm(b)) - Number(alarm(a)));
  const busy = new Set(teams.flatMap((team) => [team.root.id, ...team.members.map((m) => m.task.id)]));
  const finished = justFinished(tasks, now, new Set([...busy, ...answers.map(({ task }) => task.id)])).slice(0, FINISHED_ROWS);
  // No Canvas, quem terminou numa pergunta também tem cartão: sem ele, o chat aberto ali sumiria na hora de responder.
  const asking = answers.flatMap(({ kind, task }) => (kind === "question" && isSettled(task.status) && !busy.has(task.id) ? [task] : []));
  const sessions = (sessionsQuery.data ?? []).filter((session) =>
    !session.task_id && session.phase !== "ended" && includes(projectOf(session.cwd, projects ?? [])?.id));
  const services = (useServices().data ?? []).filter((service) => scope.includes(service.project_id) && hasProcess(service.status));

  const usage = useResourceUsage(settings.serviceUsage && services.length > 0).data;
  const jobs = (useJobs().data ?? []).filter(isRunning);
  // Os subagentes que as CLIs abriram dentro das tarefas que rodam e das sessões do terminal.
  const runners = teams.flatMap((team) => [team.root, ...team.members.map((m) => m.task)]).filter((task) => task.status === "running");
  const subagents = useQueries({ queries: runners.map(cliSubagentsQuery), combine: dataOf });
  const helpers = [...runners.flatMap((task, i) => taskHelpers(task, subagents[i] ?? [], now)), ...sessions.flatMap((session) => sessionHelpers(session, now))];
  const openHelper = (helper: LiveHelper) => void (helper.task
    ? navigate({ to: conversationRoute(helper.task), params: { taskId: helper.task.id }, search: { subagent: helper.id } })
    : navigate({ to: "/sessions/$agent/$sessionId", params: { agent: helper.agent, sessionId: helper.id } }));

  // Na lista, a linha tracejada do canvas é uma linha de texto em cada equipe que fala com outro agent da tela.
  const list = layout === "list";
  const trees = useCommsTrees(list ? [...teams.map(({ root }) => root.id), ...finished.map((task) => task.id)] : []);
  const talks = useTalks(list, teams, finished, sessions, trees);

  const working = ordered.length + sessions.length;
  const task = opened?.kind === "task" ? tasks.find((other) => other.id === opened.id) : undefined;
  const session = opened?.kind === "session" ? sessions.find((other) => other.id === opened.id) : undefined;
  const open = (next: NonNullable<Opened>) => setOpened(opened?.id === next.id ? null : next);

  const layouts = (
    <SegmentedControl aria-label={t("live.view")} value={layout} onValueChange={(v) => v && setLayout(v as LiveLayout)} className="text-xs">
      <SegmentedControlIndicator />
      <SegmentedControlItem value="canvas">{t("live.board.canvas")}</SegmentedControlItem>
      <SegmentedControlItem value="world">{t("live.board.world")}</SegmentedControlItem>
      <SegmentedControlItem value="list">{t("comms.layout.list")}</SegmentedControlItem>
    </SegmentedControl>
  );
  const title = (
    <h1 className="flex items-center gap-2 text-xl font-semibold">
      <RadioIcon aria-hidden className="text-running size-5" /> {t("live.title")}
    </h1>
  );
  const asks = answers.length > 0 && (
    <Section title={t("live.board.answers")} total={answers.length} tone="text-waiting">
      <ul className="border-waiting/50 divide-line divide-y rounded-lg border bg-[color-mix(in_oklab,var(--color-waiting)_6%,var(--color-bg))]">
        {answers.map(({ task, kind }) => (
          <AskRow key={task.id} task={task} kind={kind} root={tasks.find((other) => other.id === task.root_id)} startOpen={answers.length === 1 && layout === "list"}
            onLocate={layout !== "list" && busy.has(task.id) ? () => setFocus({ id: task.id, n: (focus?.n ?? 0) + 1 }) : undefined}
            onDismiss={() => setDismissed({ ...dismissed, [attentionTaskKey(task.id)]: attentionTaskStamp(task) })} />
        ))}
      </ul>
    </Section>
  );
  const jobStrip = settings.liveJobs && jobs.length > 0 && (
    <Section title={t("live.jobs", { count: jobs.length })}>
      <ul className="border-line divide-line divide-y rounded-lg border">{jobs.map((job) => <JobItem key={job.id} job={job} />)}</ul>
    </Section>
  );
  const running = services.length > 0 && (
    <Section title={t("live.board.services")} total={services.length}>
      <ul className="border-line divide-line divide-y rounded-lg border">
        {services.map((service) => <ServiceRow key={service.id} service={service} usage={settings.serviceUsage ? usage?.services[service.id] : undefined} />)}
      </ul>
    </Section>
  );
  const broken = (tasksQuery.isLoadingError || sessionsQuery.isError) && (
    <p role="alert" className="text-failed text-sm">{tasksQuery.isLoadingError ? tasksQuery.error.message : t("live.sessionsError")}</p>
  );
  const idle = working === 0 && answers.length === 0;
  const loading = idle && (tasksQuery.isPending || sessionsQuery.isPending);
  const empty = idle && !loading && !tasksQuery.isLoadingError;
  const aside = task ? <SubtaskPanel key={task.id} task={task} label={t("live.board.chat", { name: taskHeading(task) })} onClose={() => setOpened(null)} />
    : session ? <SessionLog key={session.id} session={session} onClose={() => setOpened(null)} /> : null;

  if (layout !== "list") {
    return (
      <div className="relative flex min-h-0 flex-1 overflow-hidden">
        <div className="relative min-w-0 flex-1 overflow-hidden">
          <Suspense fallback={<p role="status" className="av-shimmer text-muted-fg p-6 text-sm">{t("comms.loading")}</p>}>
            {layout === "world"
              ? <LiveWorld teams={teams} sessions={sessions} finished={finished} opened={opened} onOpen={open} focus={focus} panels={panels} helpers={helpers} onHelper={openHelper} services={services} stalled={stalled} />
              : <LiveCanvas teams={teams} sessions={sessions} finished={[...asking, ...finished]} asking={new Set(asking.map((task) => task.id))} tasks={tasks} opened={opened} onOpen={open} focus={focus} covered={answers.length > 0}
                helpers={helpers} helperLink={helperLink} onHelper={openHelper} stalled={stalled} />}
          </Suspense>
          {/* Só os painéis recebem o mouse: no vão entre eles, arrasta-se o canvas. */}
          <div ref={panels} className="pointer-events-none absolute start-3 top-3 flex max-h-[calc(100%-5rem)] w-[min(25rem,calc(100%-1.5rem))] flex-col gap-3 *:pointer-events-auto">
            <div className="border-line bg-bg flex items-center justify-between gap-3 rounded-lg border px-3 py-2 shadow-sm">{title}{layouts}</div>
            {broken && <div className="border-line bg-bg rounded-lg border px-3 py-2 shadow-sm">{broken}</div>}
            {asks && <div className="border-line bg-bg min-h-0 overflow-y-auto rounded-lg border p-3 shadow-sm">{asks}</div>}
            {jobStrip && <div className="border-line bg-bg shrink-0 rounded-lg border p-3 shadow-sm">{jobStrip}</div>}
            {running && <div className="border-line bg-bg shrink-0 rounded-lg border p-3 shadow-sm">{running}</div>}
          </div>
        </div>
        {aside}
      </div>
    );
  }

  return (
    <div className="relative flex min-h-0 flex-1">
      <section aria-label={t("live.title")} className="min-w-0 flex-1 overflow-y-auto px-4 py-6 md:px-8">
        <div className="mx-auto flex max-w-5xl flex-col gap-8">
          <div className="flex items-center justify-between gap-3">{title}{layouts}</div>
          {broken}
          {asks}
          {jobStrip}
          {working > 0 && (
            <Section title={t("live.board.working")} total={working}>
              <ul className="flex flex-col gap-3">
                {ordered.map((team) => (
                  <TeamCard key={team.root.id} team={team} project={projectName(team.root.origin_dir ?? team.root.cwd)}
                    stalled={stalled} helpers={helpers} opened={opened?.id ?? null} onOpen={(id) => open({ kind: "task", id })}
                    talks={talks.filter(({ ends }) => [team.root, ...team.members.map((m) => m.task)].some((task) => ends.includes(taskKey(task))))} onTalk={open} />
                ))}
                {sessions.map((item) => (
                  <SessionRow key={`${item.agent}:${item.id}`} session={item} project={projectName(item.cwd)} now={now} helpers={helpers}
                    opened={opened?.id === item.id} onOpen={() => open({ kind: "session", id: item.id })} />
                ))}
              </ul>
            </Section>
          )}
          {loading && <p role="status" className="av-shimmer text-muted-fg text-sm">{t("live.loading")}</p>}
          {empty && <LiveEmpty />}
          {finished.length > 0 && (
            <Section title={t("live.board.finished")} total={finished.length}>
              <ul className="border-line divide-line divide-y rounded-lg border">
                {finished.map((item) => <FinishedRow key={item.id} task={item} now={now} />)}
              </ul>
            </Section>
          )}
          {running}
        </div>
      </section>
      {aside}
    </div>
  );
}

const taskKey = (task: Pick<Task, "id">) => nodeKey({ kind: "task", id: task.id });

/** Uma conversa de lado na lista: quem fala com quem, quantas mensagens e o que o clique abre (quem recebeu a última). */
interface TalkLine {
  ends: string[];
  from: string;
  to: string;
  both: boolean;
  total: number;
  open: NonNullable<Opened>;
}

function useTalks(on: boolean, teams: LiveTeam[], finished: Task[], sessions: ActiveSession[], trees: ReturnType<typeof useCommsTrees>): TalkLine[] {
  const { t } = useTranslation();
  if (!on) return [];
  const agents = new Map<string, { key: string; parent: string | null; name: string; open: NonNullable<Opened> }>();
  const add = (task: Task, name: string, parent: string | null) => agents.set(taskKey(task), { key: taskKey(task), parent, name, open: { kind: "task", id: task.id } });
  for (const { root, members } of teams) {
    add(root, taskName(root), null);
    for (const { task } of members) add(task, task.role || taskName(task), taskKey({ id: task.parent_id ?? root.id }));
  }
  for (const task of finished) add(task, taskName(task), null);
  for (const session of sessions) {
    const key = nodeKey({ kind: "session", agent: session.agent, id: session.id });
    agents.set(key, { key, parent: null, name: session.title || t("session.untitled"), open: { kind: "session", id: session.id } });
  }
  return liveTalks([...agents.values()], Object.values(trees)).map(({ from, to, messages }) => ({
    ends: [from, to], from: agents.get(from)!.name, to: agents.get(to)!.name, both: new Set(messages.map(senderKey)).size > 1, total: messages.length,
    open: agents.get(receiverKey(messages.at(-1)!))!.open,
  }));
}

function Section({ title, total, tone, children }: { title: string; total?: number; tone?: string; children: ReactNode }) {
  return (
    <section aria-label={title} className="flex flex-col gap-2">
      <h2 className={cx("flex items-baseline gap-2 text-sm font-semibold", tone)}>
        {title} {total != null && <span className="text-muted-fg font-normal tabular-nums">{count(total)}</span>}
      </h2>
      {children}
    </section>
  );
}

/** O texto da pergunta: a que o agent registrou ou, parado no meio do turno, a do pedido em aberto. */
function useAsked(task: Task, kind: AnswerKind): string | null {
  const events = useTaskActivity(task.id, kind === "permission").data;
  if (kind === "question") return questionsForUser(task)[0]?.asked.question ?? null;
  if (kind !== "permission") return null;
  const request = events?.findLast((event) => event.type === "permission_request");
  if (request?.type !== "permission_request") return null;
  const input = request.input as { questions?: { question?: string }[] } | null;
  return input?.questions?.[0]?.question ?? request.tool;
}

/** Quem espera o usuário, numa linha: a pergunta à vista, e a resposta ao abrir. */
function AskRow({ task, kind, root, startOpen, onLocate, onDismiss }: {
  task: Task;
  kind: AnswerKind;
  root?: Task;
  startOpen: boolean;
  /** No canvas: leva a vista até o cartão dele. */
  onLocate?: () => void;
  onDismiss: () => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(startOpen);
  const asked = useAsked(task, kind);
  const name = task.parent_id && task.role ? task.role : taskName(task);
  const blocked = kind === "blocked";
  return (
    <li className="flex flex-col">
      <div className="flex min-w-0 items-center gap-3 px-3 py-2">
        <TaskFace task={task} size="xs" metadata />
        <div className="min-w-0 flex-1">
          <p className="truncate text-sm font-medium">{asked ?? t(`attention.reason.${kind}`)}</p>
          <p className="text-muted-fg truncate text-xs">
            {onLocate
              ? <PlainButton onClick={onLocate} className="cursor-pointer underline">{name}</PlainButton>
              : <Link to={conversationRoute(task)} params={{ taskId: task.id }} className="hover:underline">{name}</Link>}
            {root && <> · {taskName(root)}</>}
          </p>
        </div>
        {!blocked && (
          <Button aria-expanded={open} onClick={() => setOpen(!open)} className={cx("h-7 shrink-0 px-2 text-xs", !open && "border-waiting")}>
            {t(open ? "comms.flow.close" : "comms.flow.answer")}
          </Button>
        )}
        {kind !== "permission" && (
          <Button aria-label={t("attention.dismiss", { title: name })} title={t("attention.dismiss", { title: name })} onClick={onDismiss} className="shrink-0 border-transparent bg-transparent px-1 shadow-none">
            <XIcon aria-hidden className="size-3.5" />
          </Button>
        )}
      </div>
      {open && !blocked && (
        <div className="flex flex-col gap-2 px-3 pb-3">
          <Answers task={task} />
        </div>
      )}
    </li>
  );
}

function TeamCard({ team: { root, members }, project, stalled, helpers, opened, onOpen, talks, onTalk }: {
  team: LiveTeam;
  talks: TalkLine[];
  onTalk: (opened: NonNullable<Opened>) => void;
  helpers: LiveHelper[];
  project: string | null;
  stalled: (task: Task) => boolean;
  opened: string | null;
  onOpen: (id: string) => void;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const mode = useCostDisplay();
  const parts = [root, ...members.map((m) => m.task)].map(taskParts);
  const sum = (values: (number | null | undefined)[]) => (values.every((v) => v == null) ? null : values.reduce<number>((all, v) => all + (v ?? 0), 0));
  const cost = costText({ spent: sum(parts.map((p) => p.spent)), api: sum(parts.map((p) => p.api)), estimated: parts.some((p) => p.estimated) }, mode);
  // Os que já terminaram dizem pouco enquanto os outros trabalham: a partir de alguns, viram uma linha só.
  const [showDone, setShowDone] = useState(false);
  const { members: rest, done } = foldDone(members, false);
  const folds = done.length > 0;
  const shown = showDone ? members : rest;
  const failed = done.filter((task) => task.status === "failed").length;
  const Chevron = showDone ? ChevronDownIcon : ChevronRightIcon;
  const openFlow = () => {
    openInFlow();
    void navigate({ to: conversationRoute(root), params: { taskId: root.id } });
  };
  const helpersOf = (task: Task, depth: number) => <HelperRows helpers={helpers.filter((helper) => helper.parent === `task:${task.id}`)} depth={depth} />;
  return (
    <li aria-label={taskName(root)} className="border-line overflow-hidden rounded-lg border">
      <div className="bg-muted/50 flex min-w-0 items-center gap-3 px-3 py-2">
        <TaskMenu task={root}>
          <Link to={conversationRoute(root)} params={{ taskId: root.id }} className="min-w-0 truncate text-sm font-semibold no-underline hover:underline">
            {taskName(root)}
          </Link>
        </TaskMenu>
        {project && <span className="text-muted-fg shrink-0 text-xs">{project}</span>}
        <span className="text-muted-fg ms-auto flex shrink-0 items-center gap-3 text-xs tabular-nums">
          <TaskDuration task={root} />
          {cost && <span>{cost}</span>}
          {members.length > 0 && (
            <PlainButton onClick={openFlow} className="text-fg inline-flex cursor-pointer items-center gap-1 hover:underline">
              <NetworkIcon aria-hidden className="size-3.5" /> {t("comms.layout.flow")}
            </PlainButton>
          )}
        </span>
      </div>
      <ul className="divide-line/60 divide-y">
        <AgentRow task={root} name={null} depth={0} stalled={stalled(root)} opened={opened === root.id} onOpen={() => onOpen(root.id)} />
        {helpersOf(root, 1)}
        {shown.map(({ task, depth }) => (
          <Fragment key={task.id}>
            <AgentRow task={task} name={task.role || taskName(task)} depth={depth} stalled={stalled(task)}
              opened={opened === task.id} onOpen={() => onOpen(task.id)} />
            {helpersOf(task, depth + 1)}
          </Fragment>
        ))}
        {folds && (
          <li>
            <PlainButton aria-expanded={showDone} onClick={() => setShowDone(!showDone)}
              className="text-muted-fg hover:bg-muted/60 hover:text-fg flex w-full cursor-pointer items-center gap-2 px-3 py-2 ps-7 text-start text-xs">
              <Chevron aria-hidden className="size-3.5" />
              {done.length > failed && t("live.board.done", { count: done.length - failed })}
              {failed > 0 && <span className="text-failed">{t("live.board.failed", { count: failed })}</span>}
            </PlainButton>
          </li>
        )}
        {talks.map((talk) => (
          <li key={talk.ends.join("|")}>
            <PlainButton onClick={() => onTalk(talk.open)} className="text-muted-fg hover:bg-muted/60 hover:text-fg flex w-full cursor-pointer items-center gap-2 px-3 py-2 text-start text-xs">
              <MessagesSquareIcon aria-hidden className="size-3.5 shrink-0" />
              <span className="min-w-0 truncate">{talk.from} {talk.both ? "↔" : "→"} {talk.to}</span>
              <span className="shrink-0 tabular-nums">{t("comms.treeMessages", { count: talk.total })}</span>
            </PlainButton>
          </li>
        ))}
      </ul>
    </li>
  );
}

/** Uma linha por agent: quem é, o que faz agora (ou em que deu) e o que mudou no código. */
function AgentRow({ task, name, depth, stalled, opened, onOpen }: {
  task: Task;
  /** Nulo em quem começou a equipe: o título já está no cabeçalho. */
  name: string | null;
  depth: number;
  stalled: boolean;
  opened: boolean;
  onOpen: () => void;
}) {
  const { t } = useTranslation();
  const settled = isSettled(task.status);
  const waits = needsUser(task);
  return (
    <li aria-label={name ?? AGENT_LABEL[task.agent]}>
      <TaskMenu task={task}><PlainButton aria-expanded={opened} onClick={onOpen}
        className={cx("hover:bg-muted/60 grid w-full cursor-pointer grid-cols-[minmax(0,13rem)_minmax(0,1fr)_auto] items-center gap-3 px-3 py-2 text-start", opened && "bg-muted", stalled && "bg-waiting/10")}>
        <span className="flex min-w-0 items-center gap-2" style={{ paddingInlineStart: `${depth}rem` }}>
          <StatusDot status={task.status} />
          <span className="sr-only">{t(`task.status.${task.status}`)}: </span>
          <TaskFace task={task} size="xs" metadata />
          <span className={cx("min-w-0 truncate text-sm", settled ? "text-muted-fg" : "font-medium")}>{name ?? AGENT_LABEL[task.agent]}</span>
        </span>
        <span className="min-w-0 text-xs">
          {waits ? <span className="text-waiting font-medium">{t("wait.permission")}</span>
            : task.status === "running" ? <NowLine task={task} stalled={stalled} />
              : settled ? <span className={cx("block truncate", task.status === "failed" ? "text-failed" : "text-muted-fg")}>{task.summary ? messageLine(panelsAsText(task.summary)) : t(`task.status.${task.status}`)}</span>
                : <span className="text-muted-fg flex items-center gap-1.5"><ClockIcon aria-hidden className="size-3.5" />{waitText(task, t) ?? t(`task.status.${task.status}`)}</span>}
        </span>
        <span className="flex min-w-16 justify-end text-xs"><Diff task={task} /></span>
      </PlainButton></TaskMenu>
    </li>
  );
}

function Diff({ task }: { task: Task }) {
  const state = task.worktree?.state;
  const diff = useTaskReview(task.id, !!state && state !== "discarded", 30_000, task.status === "running" ? 30_000 : false).data;
  if (!diff || (diff.additions === 0 && diff.deletions === 0)) return null;
  return <span className="tabular-nums"><span className="text-completed">+{count(diff.additions)}</span> <span className="text-failed">−{count(diff.deletions)}</span></span>;
}

/** Os subagentes de um agent, uma linha cada: não têm log próprio, e o clique abre a conversa deles. */
function HelperRows({ helpers, depth }: { helpers: LiveHelper[]; depth: number }) {
  const { t } = useTranslation();
  return helpers.map((helper) => {
    const title = helper.title ?? t("session.untitled");
    return (
      <li key={helper.key} aria-label={title} className="text-muted-fg grid grid-cols-[minmax(0,13rem)_minmax(0,1fr)_auto] items-center gap-3 px-3 py-1.5 text-xs">
        <span className="flex min-w-0 items-center gap-2" style={{ paddingInlineStart: `${depth}rem` }}>
          <span role="img" aria-label={t(helper.active ? "live.helper.active" : "live.helper.idle")} className={cx("size-2 shrink-0 rounded-pill", helper.active ? "bg-running motion-safe:animate-pulse" : "border-muted-fg border")} />
          {cloneElement(helperLink(helper), { className: "min-w-0 truncate" }, title)}
        </span>
        <span className="truncate font-mono" title={helper.text ?? undefined}>{helper.text ?? t("live.noLines")}</span>
        <Ago iso={helper.at} />
      </li>
    );
  });
}

function SessionRow({ session, project, now, helpers, opened, onOpen }: {
  session: ActiveSession;
  project: string | null;
  now: number;
  helpers: LiveHelper[];
  opened: boolean;
  onOpen: () => void;
}) {
  const { t } = useTranslation();
  const active = session.phase === "running" || session.phase === "background";
  const title = session.title || t("session.untitled");
  return (
    <li aria-label={title} className="border-line overflow-hidden rounded-lg border">
      <SessionMenu session={session}><PlainButton aria-expanded={opened} onClick={onOpen}
        className={cx("hover:bg-muted/60 grid w-full cursor-pointer grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 gap-y-1 px-3 py-2 text-start", opened && "bg-muted")}>
        <span className="flex min-w-0 items-center gap-2 text-sm font-semibold">
          <AgentFace agent={session.agent} size="xs" />
          <span className="truncate">{title}</span>
          {project && <span className="text-muted-fg shrink-0 text-xs font-normal">{project}</span>}
          {session.model && <span className="text-muted-fg shrink-0 font-mono text-xs font-normal">{session.model}</span>}
          {session.desktop?.effort && <span className="text-muted-fg shrink-0 text-xs font-normal">{session.desktop.effort}</span>}
          {session.desktop ? <DesktopBadge desktop={session.desktop} />
            : <span className="text-muted-fg border-line shrink-0 rounded-pill border px-1.5 text-xs font-normal">{t("live.badgeSession")}</span>}
        </span>
        <time dateTime={session.last_event_at} className="text-muted-fg text-xs tabular-nums">
          {t("comms.flow.since", { time: elapsed(Math.max(1000, now - Date.parse(session.last_event_at))) })}
        </time>
        <span className={cx("col-span-2 truncate font-mono text-xs", active ? "text-running" : "text-muted-fg")}>{sessionNow(session, t)}</span>
      </PlainButton></SessionMenu>
      <ul className="divide-line/60 divide-y empty:hidden"><HelperRows helpers={helpers.filter((helper) => helper.parent === `session:${session.agent}:${session.id}`)} depth={1} /></ul>
    </li>
  );
}

function FinishedRow({ task, now }: { task: Task; now: number }) {
  const { t } = useTranslation();
  const failed = task.status === "failed";
  const Icon = failed ? CircleXIcon : CheckCircle2Icon;
  const title = taskName(task);
  return (
    <li className="flex min-w-0 items-center gap-3 px-3 py-2">
      <Icon aria-hidden className={cx("size-4 shrink-0", failed ? "text-failed" : "text-completed")} />
      <span className="sr-only">{t(`task.status.${task.status}`)}: </span>
      <span className="flex min-w-0 flex-1 flex-col">
        <Link to={conversationRoute(task)} params={{ taskId: task.id }} className="truncate text-sm font-medium no-underline hover:underline">{title}</Link>
        {task.summary && <span className={cx("truncate text-xs", failed ? "text-failed" : "text-muted-fg")}>{messageLine(panelsAsText(task.summary))}</span>}
      </span>
      <span className="text-xs"><Diff task={task} /></span>
      <time dateTime={task.finished_at ?? task.created_at} className="text-muted-fg shrink-0 text-xs">{relative(task.finished_at ?? task.created_at, now)}</time>
      {task.status === "review" && (
        <ActionButton id="task.review" target={{ kind: "task", task }} aria-label={t("home.review", { title })} className="h-auto shrink-0 px-2 py-1 text-xs">
          <span>{t("home.inspect")}</span>
        </ActionButton>
      )}
    </li>
  );
}

/** A sessão do terminal roda fora do app: aqui dá para ler o fim dela, e responder é na tela da sessão. */
function SessionLog({ session, onClose }: { session: ActiveSession; onClose: () => void }) {
  const { t } = useTranslation();
  const settings = useUserSettings();
  const update = useUpdateUserSettings();
  const title = session.title || t("session.untitled");
  const open = t("comms.open", { name: title });
  // O raciocínio não ajuda a acompanhar.
  const lines = (session.recent ?? []).filter((line) => (line.kind as string) !== "thinking");
  const list = useStickToEnd<HTMLOListElement>(`${lines.length}:${lines.at(-1)?.text}`);
  return (
    <DetailsPanel
      label={t("live.board.chat", { name: title })} closeLabel={t("comms.flow.close")} onClose={onClose}
      resize={{ label: t("conversationNav.resizeSubtask"), value: settings.subtaskWidth, clamp: subtaskWidth, save: (next) => update({ subtaskWidth: next }) }}
      selector={(
        <div className="flex min-w-0 items-center gap-2">
          <AgentFace agent={session.agent} size="xs" />
          <h2 className="min-w-0 flex-1 truncate text-sm font-medium">{title}</h2>
          <Link to="/sessions/$agent/$sessionId" params={{ agent: session.agent, sessionId: session.id }} title={open} className="text-muted-fg hover:text-fg shrink-0">
            <SquareArrowOutUpRightIcon aria-hidden className="size-4" /><span className="sr-only">{open}</span>
          </Link>
        </div>
      )}
    >
      <ol ref={list.ref} onScroll={list.onScroll} aria-label={t("live.activity")} className="h-full space-y-2 overflow-y-auto px-3 py-2 text-xs">
        {lines.length === 0 && <li className="text-muted-fg">{t("live.noLines")}</li>}
        <ActivityList lines={lines} />
      </ol>
    </DetailsPanel>
  );
}
