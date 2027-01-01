// O que o turno faz agora, numa linha acima do campo da conversa.
import { useEffect, useRef, useState, type RefObject } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { BrainIcon, CornerRightDownIcon, HourglassIcon, LoaderCircleIcon, RotateCcwIcon, ShieldQuestionIcon, SquareIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { toast } from "@ui-sdk/react/toast";
import type { ProviderRetry } from "@/bindings/core";
import { api, type Task } from "@/api";
import { cx } from "@/lib/cx";
import { useNow } from "@/hooks/use-now";
import { useAgentFeature, useMoveToBackground } from "@/lib/daemon";
import { count, duration, elapsed, timeOfDay } from "@/lib/format";
import { runsCommand } from "@/lib/permissions";
import { useUserSettings } from "@/lib/settings-context";
import { toolLabel } from "@/lib/tool-label";
import { jumpToCall } from "@/lib/transcript-reveal";
import type { RunningCall, TurnStatus } from "@/lib/turn-status";
import { shortDetail } from "@/lib/work-steps";
import { BackgroundCommandDialog } from "./BackgroundCommandDialog";
import { taskRoots } from "./ChangedFiles";
import { retryText } from "./WaitReason";

/** Quanto um comando roda antes de a linha oferecer mais sobre ele: os curtos acabam antes, e o botão só piscaria. */
const LONG_MS = 3000;
/** De quanto em quanto tempo a última linha da saída é relida. */
const OUTPUT_POLL_MS = 2000;

/** A nova tentativa, com a hora dela quando falta o bastante para importar. */
function retryLine(retry: ProviderRetry, t: TFunction) {
  const text = retryText(retry, t);
  const next = retry.next_at ? Date.parse(retry.next_at) : 0;
  return next - Date.parse(retry.at) >= 5_000 ? `${text} · ${t("task.turn.retryAt", { when: timeOfDay(retry.next_at!) })}` : text;
}

/** O que a chamada faz, em palavras: a ferramenta, e se quem a usa é um subagente. */
function callText(call: RunningCall, t: TFunction) {
  const tool = toolLabel(call.name, call.input);
  return t(call.parent ? "task.turn.subagentTool" : tool === call.name ? "task.turn.tool" : "task.turn.namedTool", { tool });
}

/**
 * Uma linha só, de altura fixa: o que muda nela (o comando, o tempo, o botão que chega depois) não mexe no campo nem na conversa.
 * O agent esperando você vem em destaque.
 */
export function TurnLine({ task, status, question = false, background, plain = false, stop }: {
  task: Task;
  status: TurnStatus;
  question?: boolean;
  background: "command" | "subagent" | "both";
  /** Sem o ícone: quem mostra o estado é o companheiro ao lado. */
  plain?: boolean;
  /** Parar o turno, com o agent livre: o botão do campo fica para conversar, e este ao lado do que ele interrompe. */
  stop?: { busy: boolean; onStop: () => void };
}) {
  const { t } = useTranslation();
  const has = useAgentFeature();
  const { commandOutput } = useUserSettings();
  const line = useRef<HTMLDivElement>(null);
  const spin = "animate-spin motion-reduce:animate-none";
  const free = status.kind === "background";
  const call: (RunningCall & { ended?: boolean }) | null = status.kind === "tool" ? status : free ? status.call ?? null : null;
  const others = status.kind === "tool" || free ? status.others : undefined;
  const command = call != null && runsCommand(call.name);
  const [icon, text, tone] =
    status.kind === "permission" ? [<ShieldQuestionIcon key="i" />, t(question ? "task.turn.question" : "task.turn.permission"), "text-waiting font-medium"]
    : free ? [<HourglassIcon key="i" />, call ? callText(call, t) : t(`task.turn.background.${background}`), "text-muted-fg"]
    : status.kind === "retry" ? [<RotateCcwIcon key="i" className={spin} />, retryLine(status.retry, t), "text-waiting"]
    : status.kind === "thinking" ? [<BrainIcon key="i" className="animate-pulse motion-reduce:animate-none" />, t("task.turn.thinking"), "text-muted-fg"]
    : status.kind === "writing" ? [<LoaderCircleIcon key="i" className={spin} />, t("task.turn.writing"), "text-muted-fg"]
    : [<LoaderCircleIcon key="i" className={spin} />, status.kind === "tool" ? callText(status, t) : t("task.turn.working"), "text-muted-fg"];
  const detail = call ? shortDetail(call.detail, taskRoots(task)) : status.kind === "retry" ? status.retry.reason : null;
  const said = (
    <>
      {!plain && <span aria-hidden className={cx("flex", free && "text-running")}>{icon}</span>}
      {free && <><span className="text-running shrink-0 font-medium">{t("task.turn.free")}</span><span aria-hidden>·</span></>}
      {/* Na coluna estreita, o que roda diz mais que o nome da ferramenta. */}
      <span className={cx(call ? "shrink-0" : "min-w-0 truncate", free && detail && "hidden @2xl:inline")}>{text}</span>
      {detail && <span className="min-w-0 truncate font-mono">{detail}</span>}
    </>
  );
  return (
    <div ref={line} className="@container">
      <div className={cx("flex h-6 min-w-0 items-center gap-2 text-xs [&_svg]:size-3.5 [&_svg]:shrink-0", tone)}>
        <p role="status" className="flex min-w-0 shrink">
          {call ? (
            <Button
              title={[detail, t("task.turn.show")].filter(Boolean).join("\n")}
              onClick={() => jumpToCall(call, line.current)}
              className="hover:text-fg h-6 min-w-0 justify-start gap-2 border-transparent bg-transparent p-0 text-xs font-normal text-inherit shadow-none"
            >
              {said}
            </Button>
          ) : <span className="flex min-w-0 items-center gap-2" title={detail ?? undefined}>{said}</span>}
        </p>
        {command && commandOutput && <OutputTail key={call.id} task={task} call={call} />}
        <span className="ms-auto flex shrink-0 items-center gap-2">
          {command && !free && has(task.agent, "to_background") && <ToBackgroundButton key={`background-${call.id}`} taskId={task.id} ended={call.ended} />}
          {others && <OtherCalls task={task} calls={others} line={line} />}
          {call?.since && <RunningFor key={`time-${call.id}`} since={call.since} />}
          {task.started_at && <TurnTime task={task} compact={call != null} narrow={free && stop != null} />}
          {free && stop && (
            <Button
              aria-label={t("task.composer.stop")}
              title={t("task.composer.stopHint")}
              disabled={stop.busy}
              onClick={stop.onStop}
              className="text-muted-fg hover:text-failed size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none"
            >
              <SquareIcon aria-hidden className="size-3! fill-current" />
            </Button>
          )}
        </span>
      </div>
    </div>
  );
}

/** Verdadeiro depois que a chamada passou de [`LONG_MS`]. */
function useLong() {
  const [long, setLong] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setLong(true), LONG_MS);
    return () => clearTimeout(timer);
  }, []);
  return long;
}

/** Solta o agent do comando em andamento, como o Ctrl+B do terminal. O lugar dele já existe antes de ele aparecer. */
function ToBackgroundButton({ taskId, ended = false }: { taskId: string; ended?: boolean }) {
  const { t } = useTranslation();
  const move = useMoveToBackground();
  const shown = useLong() && !ended;
  return (
    <Button
      aria-label={t("task.turn.toBackground")}
      aria-hidden={!shown}
      className={cx("text-muted-fg hover:text-fg h-6 shrink-0 gap-1 border-transparent bg-transparent px-1 py-0 text-xs shadow-none", !shown && "invisible")}
      title={`${t("task.turn.toBackground")}\n${t("task.turn.toBackgroundHint")}`}
      disabled={!shown || move.isPending || move.isSuccess}
      onClick={() => move.mutate(taskId, { onError: (e) => toast.error(t("task.turn.toBackgroundError"), { description: e.message }) })}
    >
      <CornerRightDownIcon aria-hidden /> <span className="hidden @2xl:inline">{t("task.turn.toBackground")}</span>
    </Button>
  );
}

/** Há quanto tempo a chamada roda. Fora do `role="status"`: o leitor de tela não fala cada segundo. */
function RunningFor({ since }: { since: string }) {
  const { t } = useTranslation();
  const seconds = Math.floor((useNow(1000) - Date.parse(since)) / 1000);
  // Também esconde a espera de um daemon com o relógio adiantado.
  if (!(seconds >= 1)) return null;
  return (
    <span role="timer" title={t("task.turn.since", { time: timeOfDay(since) })} className="text-muted-fg shrink-0 tabular-nums">
      {elapsed(seconds * 1000)}
    </span>
  );
}

/** Há quanto tempo o turno está aberto. Na coluna estreita, com uma chamada na linha, só o tempo dela cabe. */
function TurnTime({ task, compact, narrow }: { task: Task; compact: boolean; narrow: boolean }) {
  const { t } = useTranslation();
  const time = duration(task, useNow(1000));
  return (
    <span title={t("task.turn.totalHint", { time: timeOfDay(task.started_at!) })} className={cx("text-muted-fg shrink-0 tabular-nums", compact && (narrow ? "hidden @2xl:inline" : "hidden @md:inline"))}>
      {t("task.turn.total", { time })}
    </span>
  );
}

/** Quantas chamadas rodam junto, e quais. */
function OtherCalls({ task, calls, line }: { task: Task; calls: RunningCall[]; line: RefObject<HTMLElement | null> }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        aria-label={t("task.turn.moreHint", { count: calls.length })}
        title={t("task.turn.moreHint", { count: calls.length })}
        className="text-muted-fg hover:text-fg h-5 shrink-0 rounded-pill px-1.5 py-0 text-xs tabular-nums"
      >
        +{count(calls.length)}
      </PopoverTrigger>
      <PopoverContent className="flex w-96 max-w-[calc(100vw-2rem)] flex-col gap-1">
        <PopoverTitle className="text-sm font-medium">{t("task.turn.moreTitle")}</PopoverTitle>
        <ul className="flex max-h-60 flex-col overflow-y-auto">
          {calls.map((call) => (
            <li key={call.id}>
              <Button
                onClick={() => { setOpen(false); jumpToCall(call, line.current); }}
                className="hover:bg-muted h-auto w-full min-w-0 justify-start gap-2 border-transparent bg-transparent px-1.5 py-1 text-xs font-normal shadow-none"
              >
                <span className="shrink-0">{callText(call, t)}</span>
                <span className="text-muted-fg min-w-0 flex-1 truncate text-start font-mono">{shortDetail(call.detail, taskRoots(task))}</span>
                {call.since && <RunningFor since={call.since} />}
              </Button>
            </li>
          ))}
        </ul>
      </PopoverContent>
    </Popover>
  );
}

/**
 * A última linha da saída de um comando demorado (ADR 0086), relida enquanto ele roda; clicar abre o fim dela. Sem sessão viva, ou
 * numa CLI que não conta a saída, não aparece nada.
 */
function OutputTail({ task, call }: { task: Task; call: RunningCall & { ended?: boolean } }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const running = useLong() && !call.ended;
  const { data } = useQuery({
    queryKey: ["background-command", task.id, call.id],
    queryFn: () => api.backgroundCommand(task.id, call.id),
    enabled: running && !open,
    refetchInterval: (query) => (query.state.error ? false : OUTPUT_POLL_MS),
    retry: false,
  });
  const line = data?.output?.trimEnd().split("\n").at(-1)?.trim();
  if (!line && !open) return null;
  return (
    <>
      <Button
        aria-label={t("task.turn.output")}
        title={`${line}\n${t("task.turn.outputHint")}`}
        onClick={() => setOpen(true)}
        className="text-fg/70 hover:text-fg hidden h-6 min-w-[35%] flex-1 justify-start border-transparent bg-transparent p-0 text-xs font-normal shadow-none @md:flex"
      >
        <span className="border-line min-w-0 truncate border-s ps-2 font-mono">{line}</span>
      </Button>
      {open && (
        <BackgroundCommandDialog
          taskId={task.id}
          item={{ task_id: call.id, description: shortDetail(call.detail, taskRoots(task)) }}
          running={!call.ended}
          detail={call.since ? t("task.turn.since", { time: timeOfDay(call.since) }) : t("task.turn.working")}
          onClose={() => setOpen(false)}
        />
      )}
    </>
  );
}
