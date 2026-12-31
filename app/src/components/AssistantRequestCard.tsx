// Um pedido que espera o clique do usuário: o que muda, por quê e a resposta. É o mesmo cartão na conversa que pediu e em **Aguardando
// você** (ADR 0109), para a pessoa decidir vendo a mesma coisa nos dois lugares. Quem executa é o daemon.
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { CheckIcon, GitBranchIcon, MessageSquareTextIcon, ShieldQuestionIcon, TriangleAlertIcon, XIcon } from "lucide-react";
import { isIdle, type AssistantAction, type Task } from "@/api";
import { isBotRun, isDirectOrchestration, isOpenProposal, isPlanProposal, proposalItems, requestedWorktree } from "@/lib/assistant";
import { cx } from "@/lib/cx";
import { useTask } from "@/lib/daemon";
import { count } from "@/lib/format";
import { taskName } from "@/lib/task-name";
import { ActionButton } from "./ActionButton";
import { AssistantPlanPreview } from "./AssistantPlanPreview";
import { AssistantPullPreview } from "./AssistantPullPreview";
import { AssistantRequestPreview, requestTitle } from "./AssistantRequestPreview";

/** As mudanças da worktree que o pedido mescla, publica ou joga fora, para ver antes de responder. */
function RequestChanges({ id, onOpen }: { id: string; onOpen?: () => void }) {
  const { t } = useTranslation();
  const { data: task } = useTask(id);
  if (!task?.worktree || task.worktree.state === "discarded") return null;
  return (
    <span className="contents" onClick={onOpen}>
      <ActionButton id="task.review" target={{ kind: "task", task }} aria-label={t("home.review", { title: taskName(task) })} className="h-7 gap-1 px-2.5 text-xs">
        <GitBranchIcon aria-hidden className="size-3.5" />
        <span>{t("home.inspect")}</span>
      </ActionButton>
    </span>
  );
}

export function AssistantRequestCard({ action, task, busy, onAnswer, prepare, onReview }: {
  action: AssistantAction;
  /** A conversa em que o pedido aparece. */
  task: Task;
  /** Uma resposta desta lista ainda está indo ao daemon. */
  busy: boolean;
  onAnswer: (approve: boolean) => void;
  /** Só na conversa: põe no campo o pedido de ajuste da proposta de um plano. */
  prepare?: (draft: string) => void;
  /** O diálogo das mudanças vai abrir por cima: a caixa sai da frente. */
  onReview?: () => void;
}) {
  const { t } = useTranslation();
  const bot = isBotRun(task);
  const isPlan = isPlanProposal(action);
  const worktree = requestedWorktree(action);
  const items = prepare && isOpenProposal(action) && action.task_id === task.id ? proposalItems(action) : null;
  // Com parte aceita, o próximo passo é pedir os ajustes: aprovar passa a dizer que leva todos.
  const partial = !!items?.accepted.size && items.missing.length > 0;
  const approve = partial ? "assistant.plan.approveAll" : "assistant.actions.approve";
  // O trabalho da própria execução só sai depois que ela para. O daemon também recusa antes disso.
  const working = bot && !isIdle(task.status) && (action.arguments as { id?: string } | null)?.id === task.id;
  // O motivo vem antes do texto inteiro: no pedido de um bot, é a única explicação que a pessoa tem ali.
  const why = action.reason && (
    <p className={cx("text-muted-fg text-xs break-words", !isPlan && "ps-6")}>
      {t(bot ? "bots.requests.reason" : "assistant.actions.reason", { reason: action.reason })}
    </p>
  );
  return (
    <li
      className={cx(
        "flex flex-col gap-2.5 rounded-xl border p-3 text-sm",
        isPlan
          ? action.guarded
            ? "border-waiting/45 bg-surface"
            : "border-primary/45 bg-surface"
          // Fundo opaco: o texto comprido passa por baixo das respostas, que ficam presas no rodapé.
          : action.guarded
            ? "border-cancelled/40 bg-[color-mix(in_oklab,var(--cancelled)_5%,var(--ui-background))]"
            : "border-primary/40 bg-[color-mix(in_oklab,var(--ui-primary)_5%,var(--ui-background))]",
      )}
    >
      {!isPlan && (
        <div className="flex min-w-0 items-start gap-2">
          {action.guarded
            ? <TriangleAlertIcon aria-hidden className="text-cancelled mt-0.5 size-4 shrink-0" />
            : <ShieldQuestionIcon aria-hidden className="text-primary mt-0.5 size-4 shrink-0" />}
          <p className="min-w-0 flex-1 break-words">{requestTitle(action)}</p>
        </div>
      )}
      {!isPlan && why}
      <AssistantPlanPreview action={action} />
      <AssistantPullPreview action={action} />
      <AssistantRequestPreview action={action} />
      {isPlan && why}
      <div className={cx("flex flex-wrap items-center gap-2", !isPlan && "sticky bottom-0 -mx-3 -mt-1 -mb-3 rounded-b-xl bg-inherit ps-9 pe-3 pt-1 pb-3")}>
        <div className="min-w-0 flex-1 space-y-0.5 text-xs">
          {items && <p role="status" className="font-medium">{t("assistant.plan.progress", {
            accepted: count(items.total - items.missing.length), total: count(items.total) })}</p>}
          {/* Todo pedido de um bot espera o clique, e a orquestração direta só tem o plano: neles não há nível a citar. */}
          {action.guarded && !bot && !isDirectOrchestration(task) && (
            <p className={cx("inline-flex items-center gap-1.5 font-medium", isPlan ? "text-waiting" : "text-cancelled")}>
              {isPlan && <TriangleAlertIcon aria-hidden className="size-3.5 shrink-0" />}
              {t("assistant.actions.guarded")}
            </p>
          )}
          {working && <p className="font-medium">{t("bots.requests.working")}</p>}
        </div>
        <div className="ms-auto flex max-w-full flex-wrap gap-1.5">
          {prepare && !!items?.missing.length && (
            <Button title={t("assistant.plan.reviseHint")}
              className={cx("h-7 gap-1 px-2.5 text-xs", partial && "bg-primary text-primary-fg border-primary")}
              onClick={() => prepare(t("assistant.plan.reviseDraft", { names: items.missing.map((item) => `“${item.title}”`).join(", ") }))}>
              <MessageSquareTextIcon aria-hidden className="size-3.5" />
              <span>{t("assistant.plan.revise")}</span>
            </Button>
          )}
          {worktree && <RequestChanges id={worktree} onOpen={onReview} />}
          <Button disabled={busy || working} onClick={() => onAnswer(true)}
            className={cx("h-7 gap-1 px-2.5 text-xs", !partial && "bg-primary text-primary-fg border-primary")}
            aria-label={t(partial ? "assistant.plan.approveAllNamed" : "assistant.actions.approveNamed", { summary: action.summary })}>
            <CheckIcon aria-hidden className="size-3.5" />
            <span>{t(approve)}</span>
          </Button>
          <Button disabled={busy} onClick={() => onAnswer(false)}
            className="text-muted-fg h-7 gap-1 border-transparent bg-transparent px-2 text-xs shadow-none"
            aria-label={t("assistant.actions.denyNamed", { summary: action.summary })}>
            <XIcon aria-hidden className="size-3.5" />
            <span>{t("assistant.actions.deny")}</span>
          </Button>
        </div>
      </div>
    </li>
  );
}
