// O resultado dos comandos executados pela conversa (ADR 0068): no campo, o que vai com a próxima mensagem. No pedido já mandado,
// quem mostra é o cartão das partes (`transcript/PartCard.tsx`). O que roda, e o que vai sozinho, aparece embaixo do comando (`CommandRun.tsx`).
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { LoaderCircleIcon, SquareTerminalIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { toast } from "@ui-sdk/react/toast";
import { api, type TaskCommand } from "@/api";
import { cx } from "@/lib/cx";
import type { CommandResult } from "@/bindings/core";
import { isDue, taskCommandsQuery } from "@/lib/command-results";

const STATUS: Record<TaskCommand["state"], CommandResult["status"]> = {
  running: "running", done: "finished_unknown_exit_code", closed: "terminal_closed", not_run: "not_run",
};

function asResult(command: TaskCommand): CommandResult {
  const status = command.state !== "done" || command.exit_code == null ? STATUS[command.state] : command.exit_code === 0 ? "succeeded" : "failed";
  return { ...command, status };
}

const statusText = ({ status, exit_code }: CommandResult, t: TFunction) => t(`commandResults.${status}`, { code: exit_code ?? "?" });
const failed = ({ status }: CommandResult) => status === "failed" || status === "not_run";

export function CommandDetails({ result }: { result: CommandResult }) {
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

export function CommandStatusText({ result }: { result: CommandResult }) {
  const { t } = useTranslation();
  return <span className={cx("shrink-0 text-xs", failed(result) ? "text-failed" : "text-muted-fg")}>{statusText(result, t)}</span>;
}

/** Os comandos que vão com a próxima mensagem. */
export function useDueCommands(task: string): TaskCommand[] {
  return (useQuery(taskCommandsQuery(task)).data ?? []).filter(isDue);
}

/** No campo: cada comando com o resultado, para conferir ou tirar antes de mandar. */
export function DueCommands({ task, commands }: { task: string; commands: TaskCommand[] }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const dismiss = useMutation({
    mutationFn: (command: string) => api.sendTaskCommand(task, command, false),
    onError: (e) => toast.error(t("commandResults.dismissError"), { description: e.message }),
    onSettled: () => qc.invalidateQueries({ queryKey: taskCommandsQuery(task).queryKey }),
  });
  if (commands.length === 0) return null;
  return (
    <ul aria-label={t("commandResults.due")} className="flex flex-wrap items-center gap-1 px-3 pt-2">
      {commands.map((command) => {
        const result = asResult(command);
        const name = command.command.trim().split("\n")[0]!;
        const Icon = result.status === "running" ? LoaderCircleIcon : SquareTerminalIcon;
        return (
          <li key={command.id} className="border-line bg-muted inline-flex max-w-full items-center rounded-md border text-xs">
            <Popover>
              <PopoverTrigger className="hover:text-primary flex min-w-0 items-center gap-1 px-2 py-1" aria-label={t("commandResults.preview", { name })}>
                <Icon aria-hidden className={cx("size-3.5 shrink-0", result.status === "running" && "animate-spin motion-reduce:animate-none")} />
                <span className="max-w-52 truncate font-mono">{name}</span>
                <CommandStatusText result={result} />
              </PopoverTrigger>
              <PopoverContent className="flex w-[min(28rem,90vw)] flex-col gap-2">
                <PopoverTitle>{t("commandResults.due")}</PopoverTitle>
                <CommandDetails result={result} />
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
