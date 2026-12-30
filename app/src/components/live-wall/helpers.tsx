// Ajudantes de um cartão (subtarefas e subagentes): a faixa e a coluna do modo foco.

import { TaskMenu } from "@/components/menus/TaskMenu";
import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { ChevronDownIcon, ChevronRightIcon } from "lucide-react";
import { isSettled, type Task } from "@/api";
import { useTaskActivity } from "@/lib/daemon";
import { conversationRoute } from "@/lib/chats";
import { liveLines, type LiveLine } from "@/lib/live";
import { subagentDuration, type SubagentRow } from "@/lib/cli-subagents";
import { duration, elapsed } from "@/lib/format";
import { taskTitle } from "@/lib/task-actions";
import { cx } from "@/lib/cx";
import { useFlip } from "@/lib/use-flip";
import { TaskFace, TaskCli } from "@/components/TaskFace";
import { waitText } from "@/components/WaitReason";
import { ActivityList } from "./ActivityList";
import { PlainButton } from "@/components/PlainButton";

/** Uma subtarefa que terminou segue na faixa da tarefa mãe por este tempo. */
export const SUBTASK_LINGER_MS = 5 * 60_000;
/** Quantos pontos a faixa de ajudantes mostra recolhida. */
const HELPER_DOTS = 8;

export type HelperState = "active" | "idle" | "done" | "failed";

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
 * A faixa de ajudantes de um cartão (subagents de uma sessão, ou subtarefas e subagentes da CLI de uma tarefa): aberta (o
 * padrão), uma linha para cada um; recolhida, só a contagem e um ponto por ajudante.
 */
export function HelperStrip({ label, states, children }: { label: string; states: HelperState[]; children: ReactNode }) {
  // Aberta por padrão: o que os ajudantes estão fazendo é o que se veio ver.
  const [open, setOpen] = useState(true);
  const flip = useFlip<HTMLUListElement>();
  const Chevron = open ? ChevronDownIcon : ChevronRightIcon;
  return (
    <div className="border-line border-b text-xs">
      <PlainButton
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
      </PlainButton>
      {open && <ul ref={flip} aria-label={label} className="max-h-32 overflow-y-auto pb-1.5">{children}</ul>}
    </div>
  );
}

/** Um ajudante na faixa: estado, de quem é, a última coisa que fez e o tempo. */
export function HelperRow({ flipId, state, meta, title, last, time, face, children }: {
  /** Identidade do ajudante para a animação da faixa (`useFlip`). */
  flipId: string;
  /** O rosto do ajudante (`TaskFace`), depois do ponto de estado. */
  face?: ReactNode;
  state: HelperState;
  meta?: ReactNode;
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
export function HelperPanel({ flipId, state, meta, title, time, lines, empty, face, children }: {
  flipId: string;
  face?: ReactNode;
  state: HelperState;
  meta?: ReactNode;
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
export function HelperColumn({ label, children }: { label: string; children: ReactNode }) {
  const flip = useFlip<HTMLUListElement>();
  return (
    <aside aria-label={label} className="border-line flex min-h-0 flex-col gap-2 overflow-y-auto border-t p-3 md:border-s md:border-t-0">
      <h3 className="text-muted-fg text-xs font-medium">{label}</h3>
      <ul ref={flip} className="flex flex-col gap-2">{children}</ul>
    </aside>
  );
}

/** Com ajudantes, o corpo do cartão em foco se divide: a atividade e a coluna deles. */
export const focusBody = (split: boolean) =>
  cx(
    "grid min-h-0 flex-1",
    split ? "grid-rows-[minmax(0,3fr)_minmax(0,2fr)] md:grid-cols-[minmax(0,3fr)_minmax(0,2fr)] md:grid-rows-1" : "grid-rows-[minmax(0,1fr)]",
  );

export const helperLink = "flex max-w-[45%] min-w-0 shrink-0 no-underline hover:underline";

/** Uma subtarefa como ajudante da tarefa mãe: na faixa (linha) ou no foco (painel com as linhas dela). */
export function SubtaskHelper({ task, now, panel }: { task: Task; now: number; panel?: boolean }) {
  const { t } = useTranslation();
  const live = !isSettled(task.status);
  const events = useTaskActivity(task.id, true).data ?? [];
  const lines = liveLines(events, panel ? 12 : 1);
  const state: HelperState = live ? "active" : task.status === "failed" ? "failed" : "done";
  const title = taskTitle(task);
  const link = (label: ReactNode) => (
    <TaskMenu task={task}><Link to="/tasks/$taskId" params={{ taskId: task.id }} className={helperLink}>{label}</Link></TaskMenu>
  );
  const shared = { flipId: task.id, state, title, meta: <TaskCli task={task} variant="plain" />, time: duration(task, now), face: <TaskFace task={task} size="xs" metadata /> };
  return panel ? (
    <HelperPanel {...shared} lines={lines} empty={waitText(task, t) ?? t("live.waiting")}>{link}</HelperPanel>
  ) : (
    <HelperRow {...shared} last={lines.at(-1)?.text ?? (live ? waitText(task, t) ?? "" : "")}>{link}</HelperRow>
  );
}

/** Um subagente da CLI como ajudante da tarefa: o link abre a conversa dele ao lado da conversa da tarefa. */
export function CliSubagentHelper({ task, row, now, panel }: { task: Task; row: SubagentRow; now: number; panel?: boolean }) {
  const { t } = useTranslation();
  const subagent = row.subagent!;
  const time = subagentDuration(subagent, row.status, now);
  const link = (label: ReactNode) => (
    <Link to={conversationRoute(task)} params={{ taskId: task.id }} search={{ subagent: subagent.id }} className={helperLink}>{label}</Link>
  );
  const shared = { flipId: subagent.id, state: SUBAGENT_HELPER[row.status], title: row.title, meta: row.agentType ?? subagent.model, time: time == null ? "" : elapsed(time) };
  return panel ? (
    <HelperPanel {...shared} lines={subagent.last ? [subagent.last] : []} empty={t("live.waiting")}>{link}</HelperPanel>
  ) : (
    <HelperRow {...shared} last={subagent.last?.text}>{link}</HelperRow>
  );
}

export const SUBAGENT_HELPER: Record<SubagentRow["status"], HelperState> = { running: "active", completed: "done", failed: "failed", stopped: "idle" };
