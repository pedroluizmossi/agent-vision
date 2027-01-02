// O resultado de um comando executado pela conversa, embaixo do bloco dele (ADR 0068): a saída ao vivo, como acabou e se vai ao
// agent. O terminal em que ele roda fica escondido até o usuário pedir, ou até o comando precisar dele.
import { useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { SquareIcon, TerminalIcon } from "lucide-react";
import { toast } from "@ui-sdk/react/toast";
import { api, type TaskCommand } from "@/api";
import { PlainButton } from "@/components/PlainButton";
import { panel } from "@/lib/bottom-panel";
import type { CommandResult } from "@/bindings/core";
import { refreshTaskCommands, taskCommandsQuery } from "@/lib/command-results";
import { cx } from "@/lib/cx";
import { elapsed } from "@/lib/format";
import { useUserSettings } from "@/lib/settings-context";
import { revealTerminal, wasStartedHere } from "@/lib/terminals";
import { AgentImageTask } from "./AgentImage";

/** O bloco de código do Streamdown. O botão de executar dele leva `data-run-command`. */
export const RUN_BLOCK = '[data-streamdown="code-block"]';
export const ICON_BUTTON = "text-muted-fg hover:text-fg hover:bg-muted grid size-7 shrink-0 cursor-pointer place-items-center rounded-md transition-colors disabled:cursor-not-allowed disabled:opacity-50 aria-disabled:cursor-progress";
/** O clique não tira o cursor de onde o usuário escreve. */
export const keepFocus = (event: { preventDefault: () => void }) => event.preventDefault();

/** Um comando que acaba antes disto não chega a mostrar "Rodando", que só piscaria. */
const QUICK_MS = 150;
const INTERRUPTED = 130;

/** O último comando que saiu deste bloco, e se o daemon ainda guarda `text` de algum bloco: aí o resultado é daquele. */
function useBlockCommand(task: string | null, block: string, text: string | undefined) {
  const { data } = useQuery({
    ...taskCommandsQuery(task ?? ""),
    enabled: !!task,
    select: (all) => ({
      command: all.findLast((command) => command.block === block) ?? null,
      known: text !== undefined && all.some((command) => command.command.trim() === text.trim()),
    }),
  });
  return data ?? { command: null, known: false };
}

/** Traz o bloco de volta à vista depois que o painel abre e a conversa encolhe. */
function keepInView(element: HTMLElement | null) {
  requestAnimationFrame(() => requestAnimationFrame(() => element?.closest(RUN_BLOCK)?.scrollIntoView?.({ block: "nearest" })));
}

/** `command`, menos nos primeiros instantes em que ele roda sem dizer nada: até lá fica o que já estava na tela. */
function useSettled(command: TaskCommand | null): TaskCommand | null {
  const [patient, setPatient] = useState<string | null>(null);
  const shown = useRef<TaskCommand | null>(null);
  const waiting = command?.state === "running" && !command.output && !command.needs && command.elapsed_ms < QUICK_MS && patient !== command.id;
  const id = command?.id ?? null;
  useEffect(() => {
    if (!waiting) return;
    const timer = window.setTimeout(() => setPatient(id), QUICK_MS);
    return () => window.clearTimeout(timer);
  }, [waiting, id]);
  if (!waiting) shown.current = command;
  return shown.current;
}

/**
 * Abre o terminal quando o comando pede uma senha ou ocupa a tela, e o esconde no fim, se foi isto que o abriu. Só na janela
 * que executou: outra, com a mesma conversa, não muda de tela sozinha.
 */
function useTerminalOnDemand(command: TaskCommand | null, block: string, strip: RefObject<HTMLElement | null>) {
  const opened = useRef<{ id: string; focus: Element | null } | null>(null);
  const { id, needs, state, terminal_id: terminal } = command ?? {};
  useEffect(() => {
    if (!id || !terminal) return;
    if (needs && opened.current?.id !== id && wasStartedHere(block)) {
      // Com o painel já aberto, quem o esconde é o usuário.
      opened.current = { id, focus: panel.isOpen() ? null : document.activeElement };
      revealTerminal(terminal);
      keepInView(strip.current);
    } else if (state !== "running" && opened.current?.id === id) {
      const { focus } = opened.current;
      opened.current = null;
      if (!focus || panel.activeTerminal() !== terminal) return;
      const inside = !!document.activeElement?.closest("[data-terminal]");
      panel.setOpen(false);
      if (inside && focus instanceof HTMLElement && focus.isConnected) queueMicrotask(() => focus.focus());
    }
  }, [id, needs, state, terminal, block, strip]);
}

const isInterrupted = (command: TaskCommand) => command.state === "done" && (command.stopped || command.exit_code === INTERRUPTED);

function status(command: TaskCommand, t: TFunction): { text: string; tone: string } {
  if (command.state === "running") {
    if (command.needs === "password") return { text: t("commandRun.password"), tone: "text-waiting" };
    if (command.needs === "screen") return { text: t("commandRun.screen"), tone: "text-waiting" };
    return { text: t("commandRun.running"), tone: "text-running" };
  }
  if (command.state === "closed") return { text: t("commandRun.closed"), tone: "text-muted-fg" };
  if (command.state === "not_run") return { text: t("commandRun.notRun"), tone: "text-failed" };
  if (isInterrupted(command)) return { text: t("commandRun.interrupted"), tone: "text-muted-fg" };
  if (command.exit_code) return { text: t("commandRun.failed", { code: command.exit_code }), tone: "text-failed" };
  if (command.exit_code === null) return { text: t("commandRun.unknown"), tone: "text-muted-fg" };
  return { text: t(command.output ? "commandRun.done" : "commandRun.noOutput"), tone: "text-muted-fg" };
}

/** A saída, numa altura fixa que acompanha o fim enquanto o comando roda. */
function Output({ text, running, truncated }: { text: string; running: boolean; truncated: boolean }) {
  const { t } = useTranslation();
  const box = useRef<HTMLPreElement>(null);
  // Quem rolou para cima está lendo: a saída nova não o tira de lá.
  const following = useRef(true);
  const [all, setAll] = useState(false);
  const [long, setLong] = useState(false);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el || all) return;
    setLong(el.scrollHeight > el.clientHeight + 4);
    if (following.current) el.scrollTop = el.scrollHeight;
  }, [text, all]);
  return (
    <>
      <pre ref={box} tabIndex={long && !all ? 0 : undefined} aria-label={t("commandRun.output")}
        onScroll={({ currentTarget: el }) => { following.current = el.scrollHeight - el.scrollTop - el.clientHeight < 8; }}
        className={cx("overflow-auto px-3 pt-2 font-mono text-[length:var(--av-code-font-size,13px)] leading-relaxed whitespace-pre-wrap wrap-anywhere", !all && "max-h-32")}>
        {text}
      </pre>
      {!running && (long || truncated) && (
        <p className="text-muted-fg flex flex-wrap gap-x-3 px-3 pt-1 text-xs">
          {long && <TextButton onClick={() => setAll(!all)}>{t(all ? "commandRun.less" : "commandRun.more")}</TextButton>}
          {truncated && <span>{t("commandResults.truncated")}</span>}
        </p>
      )}
    </>
  );
}

function TextButton(props: { onClick: () => void; disabled?: boolean; children: ReactNode }) {
  return <PlainButton {...props} onMouseDown={keepFocus} className="hover:text-fg cursor-pointer underline underline-offset-3 disabled:opacity-50" />;
}

/** Se o agent recebe o resultado, com o botão que muda isso. */
function Delivery({ task, command }: { task: string; command: TaskCommand }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const off = useUserSettings().commandResults === "off";
  const send = useMutation({
    mutationFn: (value: boolean) => api.sendTaskCommand(task, command.id, value),
    onError: (e) => toast.error(t("commandRun.sendError"), { description: e.message }),
    onSettled: () => refreshTaskCommands(qc, task),
  });
  const button = (value: boolean) => (
    <TextButton onClick={() => send.mutate(value)} disabled={send.isPending}>{t(value ? "commandRun.send" : "commandRun.dontSend")}</TextButton>
  );
  if (command.state === "running") return null;
  if (command.sent) return <span>{t("commandRun.sent")}</span>;
  if (command.held) return <>{!off && <span>{t("commandRun.held")}</span>}{button(true)}</>;
  if (!command.auto) return <><span>{t("commandRun.withNext")}</span>{button(false)}</>;
  if (command.sends_in_ms === null) return <span>{t("commandRun.sending")}</span>;
  return <><span className="tabular-nums">{t("commandRun.sendsIn", { seconds: Math.max(1, Math.ceil(command.sends_in_ms / 1000)) })}</span>{button(false)}</>;
}

const FOOT = "text-muted-fg flex min-h-9 flex-wrap items-center gap-x-2.5 gap-y-0.5 py-1 pr-2 pl-3 text-xs";

/** O resultado de um comando deste bloco, ou nada se ele não rodou. `told`: o que o agent recebeu, quando o daemon já não o tem. */
export function CommandRun({ block, told }: { block: string; told: CommandResult | null }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const task = useContext(AgentImageTask);
  const { command: current, known } = useBlockCommand(task, block, told?.command);
  const command = useSettled(current);
  const strip = useRef<HTMLDivElement>(null);
  useTerminalOnDemand(current, block, strip);
  const stop = useMutation({
    mutationFn: (id: string) => api.stopTaskCommand(task!, id),
    onError: (e) => toast.error(t("commandRun.stopError"), { description: e.message }),
    onSettled: () => refreshTaskCommands(qc, task!),
  });
  if (!task || !command) {
    if (!told || known) return null;
    const failed = told.status === "failed" || told.status === "not_run";
    return (
      <div data-command-result className="border-line border-t">
        {told.output && <Output text={told.output} running={false} truncated={told.truncated} />}
        <div className={FOOT}>
          <span className={cx("font-medium", failed ? "text-failed" : undefined)}>{t(`commandResults.${told.status}`, { code: told.exit_code ?? "?" })}</span>
          <span className="ms-auto">{t("commandRun.sent")}</span>
        </div>
      </div>
    );
  }
  const running = command.state === "running";
  const { text, tone } = status(command, t);
  const show = async () => {
    // Um terminal que ninguém abriu fecha sozinho depois de um tempo parado.
    const open = await api.terminals().catch(() => null);
    if (open && !open.some((terminal) => terminal.id === command.terminal_id)) toast.info(t("commandRun.terminalGone"));
    else {
      revealTerminal(command.terminal_id);
      keepInView(strip.current);
    }
  };
  return (
    <div ref={strip} data-command-result className="border-line border-t">
      {command.output && <Output key={command.id} text={command.output} running={running} truncated={command.truncated} />}
      <div className={FOOT}>
        <span role="status" className={cx("font-medium", tone)}>{text}</span>
        {(!running || command.elapsed_ms >= 1000) && command.state !== "not_run" && <span className="tabular-nums">{elapsed(command.elapsed_ms)}</span>}
        <span className="ms-auto flex items-center gap-2"><Delivery task={task} command={command} /></span>
        <span className="flex items-center">
          {running && (
            <PlainButton aria-label={t("commandRun.stop")} title={t("commandRun.stop")} disabled={stop.isPending} onMouseDown={keepFocus}
              onClick={() => stop.mutate(command.id)} className={ICON_BUTTON}>
              <SquareIcon aria-hidden className="size-3.5" />
            </PlainButton>
          )}
          <PlainButton aria-label={t("commandRun.show")} title={t("commandRun.show")} onClick={() => void show()} className={ICON_BUTTON}>
            <TerminalIcon aria-hidden className="size-4" />
          </PlainButton>
        </span>
      </div>
    </div>
  );
}
