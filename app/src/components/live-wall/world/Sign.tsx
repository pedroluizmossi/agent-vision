// A placa de um terreno: de quem é, o que acontece agora e, se alguém espera o usuário, a resposta ali mesmo.
import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { NodeProps } from "@xyflow/react";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import type { Task } from "@/api";
import { NowLine } from "@/components/NowLine";
import { PlainButton } from "@/components/PlainButton";
import { StatusDot } from "@/components/StatusBadge";
import { waitText } from "@/components/WaitReason";
import { questionsForUser } from "@/lib/asked-question";
import { cx } from "@/lib/cx";
import { count } from "@/lib/format";
import type { PlotState, WorldActor, WorldPlot } from "@/lib/live-world";
import { taskName } from "@/lib/task-name";
import { Answers, canAnswer } from "../Answers";
import { sessionNow } from "../session-now";
import type { SignNode } from "./nodes";

/** A placa cresce até tantas vezes para continuar legível de longe. */
export const SIGN_GROWS = 1.5;
/** Com o projeto, o nome e o texto em duas linhas. */
const SIGN = 80;
/** Quanto ela sobe na borda de baixo do terreno. */
export const SIGN_LIFT = 8;
/** O espaço dela embaixo do terreno. */
export const SIGN_HEIGHT = SIGN * SIGN_GROWS;

const DOT = { waiting: "blocked", stalled: "waiting", retry: "queued", running: "running", queued: "queued", done: "completed" } as const satisfies Record<PlotState, string>;

/** O que a placa diz embaixo do nome: primeiro o que espera o usuário, depois por que não anda, depois o que ele faz agora. */
function SignText({ plot }: { plot: WorldPlot }) {
  const { t } = useTranslation();
  if (plot.kind === "finished") return <>{t("live.world.finished", { count: plot.actors.length })}</>;
  if (plot.session) return <>{sessionNow(plot.session, t)}</>;
  const asking = plot.actors.find((actor) => actor.mood === "asking")?.task;
  if (asking) return <>{questionsForUser(asking)[0]?.asked.question ?? waitText(asking, t) ?? t("live.world.mood.asking")}</>;
  const quiet = plot.actors.find((actor) => actor.mood === "stalled")?.task;
  if (quiet) return <NowLine task={quiet} stalled lines />;
  const stuck = plot.actors.find((actor) => actor.mood === "retry")?.task;
  const text = stuck ? waitText(stuck, t) : null;
  if (text) return <>{text}</>;
  const busy = plot.actors.find((actor) => actor.task?.status === "running")?.task;
  if (busy) return <NowLine task={busy} lines />;
  return <>{(plot.actors[0]!.task && waitText(plot.actors[0]!.task, t)) ?? t("task.status.queued")}</>;
}

/** A mesma resposta do painel "Precisa de você", aberta em cima do mapa: fora do zoom dele, o texto tem sempre o tamanho normal. */
function AnswerHere({ task, onOpen }: { task: Task; onOpen: (open: WorldActor["open"]) => void }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const name = taskName(task);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger className="nodrag border-waiting h-6 shrink-0 px-1.5 text-xs" aria-label={`${t("comms.flow.answer")}: ${name}`}>{t("comms.flow.answer")}</PopoverTrigger>
      <PopoverContent className="flex w-96 max-w-[90vw] flex-col gap-2">
        <PopoverTitle className="truncate text-sm font-medium">
          <PlainButton className="cursor-pointer hover:underline" onClick={() => { setOpen(false); onOpen({ kind: "task", id: task.id }); }}>{name}</PlainButton>
        </PopoverTitle>
        <Answers task={task} />
      </PopoverContent>
    </Popover>
  );
}

export function Sign({ data: { plot, phase, project, hidden, onOpen } }: NodeProps<SignNode>) {
  const { t } = useTranslation();
  const asking = plot.actors.find((actor) => actor.mood === "asking" && actor.task && canAnswer(actor.task))?.task;
  const title = plot.kind === "finished" ? t("live.board.finished") : plot.title || t("session.untitled");
  return (
    <section
      aria-label={title} data-state={plot.state} data-phase={phase}
      className={cx("av-world-sign bg-bg flex w-60 origin-top flex-col gap-0.5 rounded-lg border px-3 py-1.5", plot.state === "waiting" ? "border-waiting ring-waiting/40 ring-2" : plot.state === "stalled" ? "border-waiting" : "border-line")}
    >
      {project && <span className="text-muted-fg truncate text-[11px] leading-none" title={project}>{project}</span>}
      <span className="flex min-w-0 items-center gap-2 text-sm font-semibold">
        <StatusDot status={DOT[plot.state]} />
        <span className="min-w-0 truncate" title={title}>{title}</span>
        {hidden > 0 && <span className="text-muted-fg ms-auto shrink-0 text-xs font-normal tabular-nums" title={t("live.world.more", { count: hidden })}>+{count(hidden)}</span>}
      </span>
      <span className="flex min-w-0 items-start gap-2">
        <span className={cx("line-clamp-2 min-w-0 flex-1 text-xs", plot.state === "waiting" ? "text-waiting" : "text-muted-fg")}><SignText plot={plot} /></span>
        {asking && <AnswerHere task={asking} onOpen={onOpen} />}
      </span>
    </section>
  );
}
