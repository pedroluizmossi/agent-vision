import { portable } from "@/lib/message";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { ArrowRightLeftIcon, KeyRoundIcon, MessageSquarePlusIcon, PencilLineIcon, RotateCwIcon } from "lucide-react";
import { api, type RemedyAction, type Task } from "@/api";
import { useClaudeAccounts, useProjects } from "@/lib/daemon";
import { runAction } from "@/lib/actions";
import type { TaskData } from "@/lib/actions/tasks";
import { cx } from "@/lib/cx";
import { handoffOf, onlyBackground, openHandoff } from "@/lib/handoff";
import { projectOf } from "@/lib/projects";
import { LOGIN_COMMANDS, remediesOf } from "@/lib/remedies";
import { useRunInTerminal } from "@/lib/terminals";
import { ActionButton } from "./ActionButton";

/** O comando que entra na conta em que a tarefa rodou. */
export function useTaskLogin(task: TaskData): string {
  const claude = task.agent === "claude_code";
  const accounts = useClaudeAccounts(task.failure === "auth" && claude).data?.accounts;
  // A consulta desligada ainda devolve o que está no cache: sem conferir o agent, o Codex recebia o login do Claude.
  const account = claude ? accounts?.find((a) => (task.account ? a.name === task.account : a.primary)) : undefined;
  return account?.login ?? LOGIN_COMMANDS[task.agent];
}

/**
 * Os botões que resolvem a falha de uma tarefa, os mesmos na conversa e nas listas; o primeiro é o mais indicado.
 * `compact`: numa linha de lista, com o nome da tarefa (`title`) no rótulo e sem o que só faz sentido na conversa.
 */
export function FailureActions({ task, compact = false, title = "", className }: { task: TaskData; compact?: boolean; title?: string; className?: string }) {
  const { t } = useTranslation();
  const login = useTaskLogin(task);
  // Sem conversa: a saída do login, que pode ter um código de acesso, não vai a agent nenhum.
  const runInTerminal = useRunInTerminal("");
  // O login não depende da pasta, e o terminal só abre nas que o daemon conhece: para a tarefa de fora dos projetos, a de um deles.
  const projects = useProjects().data ?? [];
  const folder = projectOf(task.cwd, projects) ? task.cwd : (projects[0]?.path ?? task.cwd);
  const actions = remediesOf(task).filter((action) => !compact || action !== "handoff")
    // Reenviar toma o lugar da tarefa, que ainda está de pé pelo segundo plano.
    .filter((action) => !onlyBackground(task) || (action !== "retry" && action !== "edit_retry"));
  // O resumo das listas não tem o modelo nem a autonomia: quem edita precisa da tarefa inteira.
  const edit = () => (compact ? api.task(task.id) : Promise.resolve(task as Task)).then(
    (full) => void runAction("tasks.delegate", full),
    (e: Error) => toast.error(t("failure.retryError"), { description: e.message }),
  );
  const run: Record<Exclude<RemedyAction, "retry">, () => unknown> = {
    login: () => runInTerminal(folder, login, { block: "login", reveal: true }),
    edit_retry: edit,
    fresh: () => runAction("tasks.delegate", {
      kind: "prefill",
      prompt: t("failure.freshPrompt", { prompt: task.prompt, summary: task.summary ?? "" }),
      parts: portable(task.parts),
      cwd: task.cwd,
    }),
    handoff: () => openHandoff(handoffOf(task)),
  };
  return actions.map((action, index) => {
    const style = cx(className, index === 0 && !compact && "bg-primary text-primary-fg border-primary");
    if (action === "retry") {
      return (
        <ActionButton key={action} id="task.retry" target={compact ? { kind: "task", task, summary: true } : { kind: "task", task: task as Task }} className={style}
          aria-label={compact ? t("home.retry", { title }) : undefined}>
          <RotateCwIcon aria-hidden /> <span>{t("failure.retry")}</span>
        </ActionButton>
      );
    }
    const Icon = ICON[action];
    const label = t(LABEL[action]);
    return (
      <Button key={action} onClick={() => void run[action]()} className={style} title={action === "login" ? t("failure.loginHint", { command: login }) : undefined}
        aria-label={compact ? t("failure.named", { action: label, title }) : undefined}>
        <Icon aria-hidden /> <span>{label}</span>
      </Button>
    );
  });
}

const LABEL = { login: "failure.login", edit_retry: "task.editRetry", fresh: "failure.fresh", handoff: "session.handoff" };
const ICON = { login: KeyRoundIcon, edit_retry: PencilLineIcon, fresh: MessageSquarePlusIcon, handoff: ArrowRightLeftIcon };
