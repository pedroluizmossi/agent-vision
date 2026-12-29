// O resultado dos comandos executados pela conversa (ADR 0068): no campo, o que ainda vai ao agent, sozinho ou com a próxima
// mensagem; no pedido já mandado, o que o agent recebeu.
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ChevronRightIcon, LoaderCircleIcon, SquareTerminalIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { toast } from "@ui-sdk/react/toast";
import { api, type TaskCommand } from "@/api";
import { cx } from "@/lib/cx";
import { isDue, taskCommandsQuery, type CommandResult } from "@/lib/command-results";

const STATUS: Record<TaskCommand["state"], CommandResult["status"]> = {
  running: "running", done: "finished_unknown_exit_code", closed: "terminal_closed", not_run: "not_run",
};

function asResult(command: TaskCommand): CommandResult {
  const status = command.state !== "done" || command.exit_code == null ? STATUS[command.state] : command.exit_code === 0 ? "succeeded" : "failed";
  return { ...command, status };
}

const statusText = ({ status, exit_code }: CommandResult, t: TFunction) => t(`commandResults.${status}`, { code: exit_code ?? "?" });
const failed = ({ status }: CommandResult) => status === "failed" || status === "not_run";

function Details({ result }: { result: CommandResult }) {
  const { t } = useTranslation();
  return (
    <>
      <pre className="max-h-40 overflow-auto text-xs whitespace-pre-wrap break-words">{result.command.trimEnd()}</pre>
      <p className="text-muted-fg text-xs break-all">{t("commandResults.folder", { folder: result.cwd })}</p>
      {result.output
        ? <pre className="bg-muted max-h-64 overflow-auto rounded-md p-2 text-xs whitespace-pre-wrap break-words">{result.output}</pre>
        : <p className="text-muted-fg text-xs">{t("commandResults.noOutput")}</p>}
      {result.truncated && <p className="text-muted-fg text-xs">{t("commandResults.truncated")}</p>}
    </>
  );
}

/** Os comandos que ainda vão ao agent. */
export function useDueCommands(task: string): TaskCommand[] {
  return (useQuery(taskCommandsQuery(task)).data ?? []).filter(isDue);
}

const listName = (commands: TaskCommand[]) =>
  commands.every((command) => command.auto) ? "commandResults.auto" : commands.some((command) => command.auto) ? "commandResults.mixed" : "commandResults.due";

/** No campo: cada comando com o resultado, para conferir ou tirar antes de mandar. */
export function DueCommands({ task, commands }: { task: string; commands: TaskCommand[] }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const dismiss = useMutation({
    mutationFn: (command: string) => api.dismissTaskCommand(task, command),
    onError: (e) => toast.error(t("commandResults.dismissError"), { description: e.message }),
    onSettled: () => qc.invalidateQueries({ queryKey: taskCommandsQuery(task).queryKey }),
  });
  if (commands.length === 0) return null;
  return (
    <ul aria-label={t(listName(commands))} className="flex flex-wrap items-center gap-1 px-3 pt-2">
      {commands.map((command) => {
        const result = asResult(command);
        const name = command.command.trim().split("\n")[0]!;
        const status = !command.auto ? statusText(result, t)
          : result.status === "running" ? t("commandResults.autoRunning") : t("commandResults.autoDone", { status: statusText(result, t) });
        const Icon = result.status === "running" ? LoaderCircleIcon : SquareTerminalIcon;
        return (
          <li key={command.id} className="border-line bg-muted inline-flex max-w-full items-center rounded-md border text-xs">
            <Popover>
              <PopoverTrigger className="hover:text-primary flex min-w-0 items-center gap-1 px-2 py-1" aria-label={t("commandResults.preview", { name })}>
                <Icon aria-hidden className={cx("size-3.5 shrink-0", result.status === "running" && "animate-spin motion-reduce:animate-none")} />
                <span className="max-w-52 truncate font-mono">{name}</span>
                <span className={cx("shrink-0", failed(result) ? "text-failed" : "text-muted-fg")}>{status}</span>
              </PopoverTrigger>
              <PopoverContent className="flex w-[min(28rem,90vw)] flex-col gap-2">
                <PopoverTitle>{t(listName([command]))}</PopoverTitle>
                <Details result={result} />
              </PopoverContent>
            </Popover>
            <Button className="text-muted-fg hover:text-fg p-1" aria-label={t("commandResults.dismiss", { name })} title={t("commandResults.dismiss", { name })}
              onClick={() => dismiss.mutate(command.id)} disabled={dismiss.isPending}>
              <XIcon aria-hidden className="size-3.5" />
            </Button>
          </li>
        );
      })}
    </ul>
  );
}

/** Na conversa: o que o agent recebeu com o pedido, fechado até o clique. */
export function SentCommands({ results }: { results: CommandResult[] }) {
  const { t } = useTranslation();
  return (
    <ul aria-label={t("commandResults.sent")} className="flex w-full max-w-[85%] flex-col items-end gap-1">
      {results.map((result, i) => (
        <li key={i} className="max-w-full min-w-0">
          <details className="group/command border-line rounded-lg border text-sm">
            <summary className="flex cursor-pointer list-none items-center gap-2 px-3 py-1.5">
              <ChevronRightIcon aria-hidden className="text-muted-fg size-3.5 shrink-0 transition-transform group-open/command:rotate-90 motion-reduce:transition-none" />
              <span className="min-w-0 truncate font-mono text-xs">{result.command.trim().split("\n")[0]}</span>
              <span className={cx("shrink-0 text-xs", failed(result) ? "text-failed" : "text-muted-fg")}>{statusText(result, t)}</span>
            </summary>
            <div className="border-line flex flex-col gap-2 border-t px-3 py-2">
              <Details result={result} />
            </div>
          </details>
        </li>
      ))}
    </ul>
  );
}
