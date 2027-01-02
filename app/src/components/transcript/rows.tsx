// Linhas e divisores da conversa: o que não é mensagem do usuário nem do agent.

import { Fragment, useMemo, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { BellIcon, BellRingIcon, CheckIcon, MessageCircleOffIcon, RotateCwIcon, ChevronRightIcon, ClockIcon, MessageSquareIcon, InboxIcon, InfoIcon, TerminalIcon, TriangleAlertIcon, WrenchIcon, XIcon, type LucideIcon } from "lucide-react";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { AGENT_LABEL, type DeliveryItem, type DeliveryNote, type Task, type TaskStatus, type TurnNote, type WatchItem } from "@/api";
import { OpenBeside } from "@/components/SubtaskPanel";
import { conversationRoute } from "@/lib/chats";
import { cx } from "@/lib/cx";
import { useProjects, useTask } from "@/lib/daemon";
import type { NoticeKind } from "@/bindings/core";
import { shortId, timeOfDay } from "@/lib/format";
import { openExternal } from "@/lib/links";
import { type Outcome, outcomeOf } from "@/lib/outcome";
import { projectOf } from "@/lib/projects";
import { taskName } from "@/lib/task-name";
import type { NoticeLine, TechnicalLine } from "@/lib/transcript";
import { turnNoteText } from "@/lib/turn-notes";
import { Markdown } from "@/components/Content";
import { STATUS_TEXT, StatusBadge } from "@/components/StatusBadge";
import { Disclosure } from "@/components/Disclosure";
import { validateRootSearch } from "@/router-search";

/** Onde a conversa continuou: o que vem abaixo foi escrito no terminal, ou voltou a ser do app. */
export function SectionDivider({ section }: { section: "terminal" | "app" }) {
  const { t } = useTranslation();
  const label = t(`transcript.section.${section}`);
  const Icon = section === "terminal" ? TerminalIcon : MessageSquareIcon;
  return (
    <div role="separator" aria-label={label} className="text-muted-fg mb-4 flex items-center gap-3 text-xs">
      <span aria-hidden className="border-line flex-1 border-t" />
      <span className="inline-flex items-center gap-1.5 font-medium"><Icon aria-hidden className="size-3.5" /> {label}</span>
      <span aria-hidden className="border-line flex-1 border-t" />
    </div>
  );
}

/** `inside`: entre as partes de uma resposta, que já têm espaço entre si. */
export function NewDivider({ inside = false }: { inside?: boolean }) {
  const { t } = useTranslation();
  return (
    <div role="separator" data-new-messages aria-label={t("conversationNav.new")} className={cx("text-primary flex items-center gap-3 text-xs font-medium", !inside && "mb-4")}>
      <span aria-hidden className="border-primary/50 flex-1 border-t" />
      {t("conversationNav.new")}
      <span aria-hidden className="border-primary/50 flex-1 border-t" />
    </div>
  );
}

/** Resultados, avisos e achados de subtarefas que o daemon trouxe: uma linha que abre, nunca um balão do usuário. */
export function DeliveryRow({ items, notes = [], taskLabel, taskFace }: {
  items: DeliveryItem[];
  notes?: DeliveryNote[];
  taskLabel?: (id: string) => string | undefined;
  taskFace?: (id: string) => ReactNode;
}) {
  const { t } = useTranslation();
  const name = (id: string) => taskLabel?.(id) ?? shortId(id);
  // Quem entregou: até três rostos lado a lado no lugar do ícone da caixa de entrada.
  const from = [...new Set([...items, ...notes].map((item) => item.child))];
  const title = [
    items.length > 0 && t("transcript.deliveries", { count: items.length }),
    notes.length > 0 && t(notes.every((note) => note.sibling) ? "transcript.siblingNotes" : "transcript.deliveryNotes", { count: notes.length }),
  ].filter(Boolean).join(" · ");
  const faces = taskFace ? from.slice(0, 3).map((id) => [id, taskFace(id)] as const).filter(([, node]) => node) : [];
  return (
    <Collapsible className="border-line mb-3 rounded-lg border">
      <CollapsibleTrigger className="text-muted-fg hover:text-fg group flex h-auto w-full items-center gap-2 border-0 bg-transparent px-3 py-2 text-start text-xs">
        <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
        {faces.length > 0 ? (
          <span className="flex shrink-0 -space-x-1.5">{faces.map(([id, node]) => <Fragment key={id}>{node}</Fragment>)}</span>
        ) : <InboxIcon aria-hidden className="size-3.5 shrink-0" />}
        <span className="min-w-0 truncate">
          {title}
          {from.length === 1 && ` · ${name(from[0]!)}`}
        </span>
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <ul className="border-line divide-line flex flex-col divide-y border-t">
          {items.map((item) => (
            <li key={item.delivery} className="flex min-w-0 flex-col gap-1.5 px-3 py-2">
              <span className="flex min-w-0 items-center gap-2 text-sm">
                {item.status ? (
                  <>
                    {taskFace?.(item.child)}
                    <StatusBadge status={item.status} className="shrink-0" />
                    <Link to="/tasks/$taskId" params={{ taskId: item.child }} search={(s) => s} className="min-w-0 truncate">
                      {name(item.child)}
                    </Link>
                    <OpenBeside id={item.child} name={name(item.child)} />
                  </>
                ) : <span className="text-muted-fg">{t("transcript.deliveryDeleted", { id: shortId(item.child) })}</span>}
              </span>
              {item.summary && <Markdown text={item.summary} className="text-muted-fg text-sm" />}
            </li>
          ))}
          {notes.map((note) => (
            <li key={note.note} className="flex min-w-0 flex-col gap-1.5 px-3 py-2">
              <span className="flex min-w-0 items-center gap-2 text-sm">
                {taskFace?.(note.child)}
                <span className={cx("shrink-0 text-xs", note.severity === "high" || note.urgent ? "text-failed" : "text-muted-fg")}>
                  {t(note.severity ? `transcript.finding.${note.severity}` : note.sibling ? "transcript.siblingNotice" : note.urgent ? "comms.tag.urgent_notice" : "comms.tag.notice")}
                </span>
                <Link to="/tasks/$taskId" params={{ taskId: note.child }} search={(s) => s} className="min-w-0 truncate">
                  {name(note.child)}
                </Link>
              </span>
              <Markdown text={note.text} className="text-muted-fg text-sm" />
            </li>
          ))}
        </ul>
      </CollapsiblePanel>
    </Collapsible>
  );
}

const OUTCOME_ICON: Record<NoticeKind, LucideIcon> = { approved: CheckIcon, approved_failed: TriangleAlertIcon, denied: XIcon, expired: ClockIcon, ignored: MessageCircleOffIcon, resumed: RotateCwIcon, task: TerminalIcon, notice: InfoIcon };

const isStatus = (status: string | null | undefined): status is TaskStatus => !!status && Object.hasOwn(STATUS_TEXT, status);

/** O fim de um pedido do assistente: o que o clique decidiu, numa linha, com a tarefa que ele abriu ou mudou a um clique. */
export function OutcomeRow({ note, subject, text }: { note: NoticeKind; subject: string; text: string }) {
  const { t } = useTranslation();
  const Icon = OUTCOME_ICON[note];
  const outcome = useMemo(() => outcomeOf(text), [text]);
  // O id pode ser de outra coisa, ou de uma tarefa apagada: só a que o daemon conhece vira link.
  const task = useTask(outcome.task ?? "").data;
  return (
    <Collapsible className="border-line rounded-lg border">
      <div className="flex items-center">
        <CollapsibleTrigger className="text-muted-fg hover:text-fg group flex h-auto min-w-0 flex-1 items-center gap-2 border-0 bg-transparent px-3 py-2 text-start text-xs">
          <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
          <Icon aria-hidden className={cx("size-3.5 shrink-0", note === "approved" && "text-completed", note === "approved_failed" && "text-failed")} />
          <span className="min-w-0 truncate"><span className="font-medium">{t(`conversationNav.note.${note}`)}</span> · {subject}</span>
        </CollapsibleTrigger>
        {task && (
          <Link to={conversationRoute(task)} params={{ taskId: task.id }} search={(s) => s} title={taskName(task)} className="shrink-0 px-3 py-2 text-xs">
            {t("transcript.outcome.open")}
          </Link>
        )}
      </div>
      <CollapsiblePanel>
        {note === "resumed" || note === "notice" || note === "task"
          ? <p className="border-line text-muted-fg border-t px-3 py-2 text-xs wrap-anywhere whitespace-pre-wrap">{text}</p>
          : <OutcomeDetail outcome={outcome} subject={subject} task={task} failed={note === "approved_failed"} />}
      </CollapsiblePanel>
    </Collapsible>
  );
}

function OutcomeDetail({ outcome, subject, task, failed }: { outcome: Outcome; subject: string; task: Task | null | undefined; failed: boolean }) {
  const { t } = useTranslation();
  const projects = useProjects().data ?? [];
  // O estado é o de agora; o resultado guarda o da hora do clique.
  const status = task?.status ?? outcome.status;
  const rows: [string, ReactNode][] = [
    [t("transcript.outcome.project"), outcome.project ?? (task && projectOf(task.origin_dir ?? task.cwd, projects)?.name)],
    [t("transcript.outcome.agent"), outcome.agent ?? (task && AGENT_LABEL[task.agent])],
    [t("transcript.outcome.status"), isStatus(status) ? <StatusBadge status={status} /> : status],
    ...outcome.fields.map(([name, value]): [string, ReactNode] => [t(`transcript.outcome.field.${name}`, { defaultValue: name.replaceAll("_", " ") }), value]),
    [t("transcript.outcome.edited"), outcome.edited.join(", ")],
  ];
  const shown = rows.filter(([, value]) => value);
  return (
    <div className="border-line text-muted-fg flex flex-col gap-2 border-t px-3 py-2 text-xs wrap-anywhere">
      <p className="whitespace-pre-wrap">{subject}</p>
      {outcome.text && <p className={cx("whitespace-pre-wrap", failed && "text-failed")}>{outcome.text}</p>}
      {shown.length > 0 && (
        <dl className="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-3 gap-y-1">
          {shown.map(([name, value]) => <Fragment key={name}><dt>{name}</dt><dd className="text-fg">{value}</dd></Fragment>)}
        </dl>
      )}
    </div>
  );
}

/** O que a conversa acompanhava aconteceu, e o daemon abriu este turno para contar. */
export function WatchedRow({ items }: { items: WatchItem[] }) {
  const { t } = useTranslation();
  return (
    <Collapsible className="border-line mb-3 rounded-lg border">
      <CollapsibleTrigger className="text-muted-fg hover:text-fg group flex h-auto w-full items-center gap-2 border-0 bg-transparent px-3 py-2 text-start text-xs">
        <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
        <BellRingIcon aria-hidden className="size-3.5 shrink-0" />
        <span className="min-w-0 truncate">
          {items.length === 1 ? `${items[0]!.title} · ${t(`watch.outcome.${items[0]!.outcome}`)}` : t("watch.happened", { count: items.length })}
        </span>
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <ul className="border-line divide-line flex flex-col divide-y border-t">
          {items.map((item) => (
            <li key={item.watch} className="flex min-w-0 flex-col gap-1.5 px-3 py-2">
              <span className="flex min-w-0 items-center gap-2 text-sm">
                {item.status ? (
                  <Link to="/tasks/$taskId" params={{ taskId: item.target }} search={(s) => s} className="min-w-0 truncate">{item.title}</Link>
                ) : item.pull ? <a href={item.pull} target="_blank" rel="noreferrer" onClick={(e) => { e.preventDefault(); void openExternal(item.pull!); }} className="min-w-0 truncate">{item.title}</a>
                  : item.workflow ? <Link to="/workflows" search={(s) => ({ ...validateRootSearch(s), tab: "runs", run: item.target })} className="min-w-0 truncate">{item.title}</Link>
                  : <span className="min-w-0 truncate">{item.title}</span>}
                <span className="text-muted-fg shrink-0 text-xs">{t(`watch.outcome.${item.outcome}`)}</span>
              </span>
              {item.summary && <Markdown text={item.summary} className="text-muted-fg text-sm" />}
            </li>
          ))}
        </ul>
      </CollapsiblePanel>
    </Collapsible>
  );
}

/**
 * O agent voltou a falar sem ninguém mandar mensagem: um comando em segundo plano terminou e a CLI abriu o turno
 * (ADR 0028). O aviso da CLI fica a um clique.
 */
export function CliTurnRow({ summary }: { summary?: string }) {
  const { t } = useTranslation();
  if (!summary) {
    return (
      <p className="text-muted-fg mb-3 flex items-center gap-2 text-xs">
        <BellIcon aria-hidden className="size-3.5 shrink-0" /> {t("transcript.cliTurn")}
      </p>
    );
  }
  return (
    <Collapsible className="border-line mb-3 rounded-lg border">
      <CollapsibleTrigger className="text-muted-fg hover:text-fg group flex h-auto w-full items-center gap-2 border-0 bg-transparent px-3 py-2 text-start text-xs">
        <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
        <BellIcon aria-hidden className="size-3.5 shrink-0" />
        <span className="min-w-0 truncate">{t("transcript.cliTurn")}</span>
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <div className="border-line border-t px-3 py-2">
          <Markdown text={summary} className="text-muted-fg text-sm" />
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

/** O que o agent-vision contou ao agent junto da mensagem (ADR 0105). */
export function TurnNotesRow({ notes }: { notes: TurnNote[] }) {
  const { t } = useTranslation();
  return (
    <div className="text-muted-fg flex items-start gap-2 text-xs">
      <InfoIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
      <div className="min-w-0 break-words">
        <span className="text-fg/80 font-medium">{t("turnNotes.title")}</span>
        {notes.length === 1 ? <> · {turnNoteText(notes[0]!)}</> : (
          <ul className="list-disc ps-4">{notes.map((note, i) => <li key={i}>{turnNoteText(note)}</li>)}</ul>
        )}
      </div>
    </div>
  );
}

/** O daemon pediu a correção de um painel: a linha abre os problemas que o agent recebeu. */
export function PanelFixRow({ fix }: { fix: { problems: string[]; attempt: number; max: number } }) {
  const { t } = useTranslation();
  return (
    <Disclosure className="text-muted-fg text-xs" triggerClassName="text-muted-fg p-0 text-xs font-normal" summary={<>
      <WrenchIcon aria-hidden className="size-3.5 shrink-0" />
      {t("agentPanel.fix", { attempt: fix.attempt, max: fix.max })}
    </>}>
      <ul className="mt-1 list-disc space-y-0.5 pl-9 wrap-anywhere">
        {fix.problems.map((problem) => <li key={problem}>{problem}</li>)}
      </ul>
    </Disclosure>
  );
}

/** Aviso do agent-vision no meio do turno (o turno rodou sem a sessão viva, um comando foi encerrado). */
export function NoticeRow({ notice }: { notice: NoticeLine }) {
  const { t } = useTranslation();
  return (
    <p className="text-muted-fg flex items-start gap-2 text-xs">
      <InfoIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
      {/* O aviso com uma lista traz um item por linha. */}
      <span className="min-w-0 break-words whitespace-pre-line">
        <span className="text-fg/80 font-medium">{t("transcript.notice")}</span> · {notice.text}
      </span>
    </p>
  );
}

export function TechnicalRow({ line }: { line: TechnicalLine }) {
  const { t } = useTranslation();
  return (
    <p
      className={cx(
        "flex items-start gap-2 font-mono text-xs break-all",
        line.kind === "error" ? "text-failed" : line.kind === "stderr" ? "text-cancelled" : "text-muted-fg",
      )}
    >
      <InfoIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
      <span className="shrink-0 tabular-nums opacity-70">{timeOfDay(line.ts)}</span>
      <span>
        {line.kind === "session"
          ? line.model
            ? t("transcript.sessionStartedWithModel", { sessionId: line.sessionId, model: line.model })
            : t("transcript.sessionStarted", { sessionId: line.sessionId })
          : line.text}
      </span>
    </p>
  );
}
