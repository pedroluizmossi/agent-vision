import { useState } from "react";
import { Link } from "@tanstack/react-router";
import { ArrowDownIcon, RotateCcwIcon, SendIcon, SquareIcon, Trash2Icon } from "lucide-react";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Field, FieldError, FieldLabel } from "@ui-sdk/react/field";
import {
  ScrollArea,
  ScrollAreaContent,
  ScrollAreaScrollbar,
  ScrollAreaScrollToEnd,
  ScrollAreaThumb,
  ScrollAreaViewport,
} from "@ui-sdk/react/scroll-area";
import { Separator } from "@ui-sdk/react/separator";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import { useNavigate } from "@tanstack/react-router";
import { AGENT_LABEL, isTerminal, type Task, type TaskEvent } from "@/api";
import { useNow } from "@/hooks/use-now";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useCancelTask, useDeleteTask, useRetryTask } from "@/lib/daemon";
import { cost, duration, shortId } from "@/lib/format";
import { useTaskChat } from "@/lib/task-chat";
import { cx } from "@/lib/cx";
import { AgentChip, StatusBadge } from "./StatusBadge";
import { Markdown } from "./Content";
import { OpenTerminalButton } from "./TerminalView";
import { Transcript } from "./Transcript";

const AUTONOMY_LABEL = { read_only: "Somente leitura", edit: "Pode editar", full: "Total" };

export function TaskView({ task, events }: { task: Task; events: TaskEvent[] }) {
  const now = useNow();
  const navigate = useNavigate();
  const chat = useTaskChat(task, events);
  const cancel = useCancelTask();
  const retry = useRetryTask();
  const [technical, setTechnical] = usePersistentState("av.showTechnical", false);
  const running = !isTerminal(task.status);

  return (
    <section className="grid min-h-0 min-w-0 grid-rows-[minmax(0,max-content)_minmax(min(20%,4rem),1fr)_minmax(0,max-content)]">
      <header className="border-line flex min-h-0 flex-col gap-3 overflow-y-auto overscroll-y-contain border-b px-4 py-4 md:px-8">
        <div className="flex flex-wrap items-start justify-between gap-4">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-3">
              <h1
                className={cx(
                  "truncate text-xl font-semibold",
                  task.role ? "capitalize" : "text-muted-fg",
                )}
              >
                {task.role || "Sem função"}
              </h1>
              <StatusBadge status={task.status} className="text-sm" />
            </div>
            <div className="text-muted-fg mt-2 flex flex-wrap items-center gap-2 text-sm">
              <AgentChip agent={task.agent} />
              <code className="font-mono text-xs">{shortId(task.id)}</code>
              {task.retry_of && (
                <Link
                  to="/tasks/$taskId"
                  params={{ taskId: task.retry_of }}
                  search={(s) => s}
                  className="text-primary text-xs underline-offset-2 hover:underline"
                >
                  reenvio de {shortId(task.retry_of)}
                </Link>
              )}
            </div>
          </div>
          {running ? (
            <Button
              className="text-failed"
              data-agent-confirm="Interrompe o agent no meio do trabalho"
              onClick={() =>
                cancel.mutateAsync(task.id).catch((e: Error) =>
                  toast.error("Não foi possível cancelar", { description: e.message }),
                )
              }
            >
              <SquareIcon /> Cancelar
            </Button>
          ) : (
            <div className="flex flex-wrap gap-2">
              {task.session_id && (
                <OpenTerminalButton
                  target={{ agent: task.agent, cwd: task.cwd, session_id: task.session_id }}
                />
              )}
              <Button
                onClick={() =>
                  retry
                    .mutateAsync(task.id)
                    .then((t) =>
                      navigate({ to: "/tasks/$taskId", params: { taskId: t.id }, search: (s) => s }),
                    )
                    .catch((e: Error) =>
                      toast.error("Não foi possível reenviar", { description: e.message }),
                    )
                }
              >
                <RotateCcwIcon /> Reenviar como nova
              </Button>
              <DeleteTaskButton task={task} />
            </div>
          )}
        </div>

        <dl className="grid grid-cols-2 gap-x-8 gap-y-2 text-sm sm:flex sm:flex-wrap">
          <Meta label="Diretório" value={task.cwd} mono wide />
          <Meta label="Autonomia" value={AUTONOMY_LABEL[task.autonomy]} />
          <Meta label="Modelo" value={task.model || "padrão"} />
          <Meta label="Duração" value={duration(task, now)} />
          {task.cost_usd != null && <Meta label="Custo" value={cost(task.cost_usd)!} />}
        </dl>

        {isTerminal(task.status) && task.summary && (
          <Collapsible defaultOpen>
            <CollapsibleTrigger className="h-auto border-0 bg-transparent px-0 text-sm font-medium">
              {task.status === "completed" ? "Resultado" : "Motivo"}
            </CollapsibleTrigger>
            <CollapsiblePanel
              className={cx(
                "mt-2 max-h-48 overflow-y-auto rounded-lg border p-3",
                task.status === "completed" ? "border-completed/50" : "border-failed/50",
              )}
            >
              <Markdown text={task.summary} />
            </CollapsiblePanel>
          </Collapsible>
        )}
      </header>

      <ScrollArea stickToEnd aria-label="Conversa" className="relative min-h-0 rounded-none border-0">
        <ScrollAreaViewport className="h-full overscroll-y-contain">
          <ScrollAreaContent className="mx-auto flex max-w-4xl flex-col gap-4 px-4 py-5 md:px-8">
            <div className="flex items-center justify-between">
              <h2 className="text-muted-fg text-xs font-medium tracking-wide uppercase">
                Conversa
              </h2>
              <label className="text-muted-fg flex items-center gap-2 text-xs">
                <Switch checked={technical} onCheckedChange={setTechnical}>
                  <SwitchThumb />
                </Switch>
                Detalhes técnicos
              </label>
            </div>
            <Separator decorative />
            <Transcript messages={chat.messages} running={running} showTechnical={technical} />
          </ScrollAreaContent>
        </ScrollAreaViewport>
        <ScrollAreaScrollbar>
          <ScrollAreaThumb />
        </ScrollAreaScrollbar>
        <ScrollAreaScrollToEnd
          aria-label="Ir para o fim da conversa"
          className="bg-bg absolute right-6 bottom-4 transition-opacity not-data-visible:pointer-events-none not-data-visible:opacity-0"
        >
          <ArrowDownIcon />
        </ScrollAreaScrollToEnd>
      </ScrollArea>

      <Composer
        disabled={running}
        canContinue={task.session_id != null}
        onSend={(text) => chat.sendMessage(text)}
        error={chat.error?.message ?? null}
      />
    </section>
  );
}

function Composer({
  disabled,
  canContinue,
  onSend,
  error,
}: {
  disabled: boolean;
  canContinue: boolean;
  onSend: (text: string) => Promise<void>;
  error: string | null;
}) {
  const [text, setText] = useState("");
  const blocked = disabled || !canContinue;
  const submit = async () => {
    const value = text.trim();
    if (!value || blocked) return;
    setText("");
    await onSend(value);
  };

  return (
    <form
      className="border-line min-h-0 overflow-y-auto overscroll-y-contain border-t px-4 py-3 md:px-8"
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
    >
      <div className="mx-auto flex max-w-4xl items-end gap-2">
        <Field className="flex-1" invalid={error != null}>
          <FieldLabel className="sr-only">Continuar a conversa</FieldLabel>
          <Textarea
            autoResize
            submitShortcut="enter"
            value={text}
            onValueChange={setText}
            disabled={blocked}
            placeholder={
              !canContinue
                ? "Esta tarefa não registrou sessão; reenvie como nova."
                : disabled
                  ? "Aguarde o agent terminar para continuar…"
                  : "Continue a conversa com o agent (Enter envia, Shift+Enter quebra linha)"
            }
            className="max-h-48 min-h-10 w-full"
          />
          {error && <FieldError match>{error}</FieldError>}
        </Field>
        <Button
          type="submit"
          disabled={blocked || !text.trim()}
          aria-label="Enviar ao agent"
          data-agent-confirm="Envia uma nova instrução e o agent volta a trabalhar"
        >
          <SendIcon />
        </Button>
      </div>
    </form>
  );
}

function DeleteTaskButton({ task }: { task: Task }) {
  const navigate = useNavigate();
  const remove = useDeleteTask();
  return (
    <AlertDialog onOpenChange={(open, details) => {
      if (open || details.returnValue !== "confirm") return;
      remove
        .mutateAsync(task.id)
        .then(() => navigate({ to: "/", search: (s) => s }))
        .catch((e: Error) => toast.error("Não foi possível excluir", { description: e.message }));
    }}>
      <AlertDialogTrigger className="text-failed">
        <Trash2Icon /> Excluir
      </AlertDialogTrigger>
      <AlertDialogBackdrop />
      <AlertDialogContent className="flex w-[min(28rem,calc(100vw-2rem))] flex-col gap-4">
        <AlertDialogTitle className="text-lg font-semibold">Excluir esta tarefa?</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">
          A tarefa e a conversa dela são apagadas do agent-vision. Os arquivos do projeto e a sessão
          no {AGENT_LABEL[task.agent]} não mudam.
        </AlertDialogDescription>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>Cancelar</AlertDialogClose>
          <AlertDialogClose value="confirm" className="text-failed">Excluir tarefa</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function Meta({
  label,
  value,
  mono,
  wide,
}: {
  label: string;
  value: string;
  mono?: boolean;
  wide?: boolean;
}) {
  return (
    <div className={cx("min-w-0", wide && "col-span-2 sm:max-w-md")}>
      <dt className="text-muted-fg text-xs">{label}</dt>
      <dd className={cx("mt-0.5 truncate tabular-nums", mono && "font-mono text-xs leading-5")} title={value}>
        {value}
      </dd>
    </div>
  );
}
