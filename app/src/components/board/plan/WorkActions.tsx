// A ação principal de um item planejado, pequena, para a linha do Plano e o cartão do Trabalho. O estado
// é do daemon: tudo aqui só pede a ação.
import { useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { api, type PlannedWorkItem } from "@/api";
import { PlannedWorkEditorDialog } from "@/components/PlannedWorkEditor";
import { runCommand } from "@/lib/commands";
import { usePresets, useTask } from "@/lib/daemon";
import { coordinatorPreset } from "@/lib/delegate-form";
import { canExecute, childrenAccepted, delegateRequest, pendingDependencies, saveWork, type WorkIndex } from "@/lib/planned-work";
import { useUserSettings } from "@/lib/settings-context";
import { useWorkReply } from "./WorkReply";

export interface WorkActionHandlers {
  /** Aceita o item em revisão; com integração, filhos ou dependências a conferir, abre o detalhe. */
  accept: (item: PlannedWorkItem) => void;
  /** Abre o Delegar com o item; um item que não pode receber execução agora abre o detalhe. */
  delegate: (item: PlannedWorkItem) => void;
  /** Pedir ajustes (em revisão) ou Responder (em espera): abre o diálogo com o texto. */
  reply: (item: PlannedWorkItem) => void;
  pending: boolean;
}

/** As ações sem botão, também para o arrastar. `reply` precisa do `WorkReplyProvider` da casca. */
export function useWorkActions(index: WorkIndex, onItem: (id: string) => void): WorkActionHandlers {
  const { t, i18n } = useTranslation();
  const client = useQueryClient();
  const openReply = useWorkReply();
  const settings = useUserSettings();
  const coordinator = coordinatorPreset(usePresets().data ?? [], settings.coordinatorPreset);
  const transition = useMutation({
    mutationFn: (item: PlannedWorkItem) => api.transitionPlannedWork(item.project_id, item.id, { action: "accept" }),
    onSuccess: (item) => {
      void saveWork(client, item);
      toast.success(t(`plannedWork.transitionDone.${item.status}`));
    },
    onError: (error) => toast.error(t("plannedWork.actionFailed"), { description: error.message }),
  });
  return {
    accept: (item) => {
      const direct = item.status === "in_review" && !item.integration_required &&
        childrenAccepted(item, index.items) && pendingDependencies(item, index.byId).length === 0;
      if (direct) transition.mutate(item);
      else onItem(item.id);
    },
    delegate: (item) => {
      if (!canExecute(item)) {
        toast.error(t("plannedWork.cannotExecute"), { description: t(`plannedWork.blockedBy.${item.blocked!}`) });
        onItem(item.id);
        return;
      }
      delegateRequest(item, i18n.resolvedLanguage?.startsWith("pt") ? "pt" : "en", coordinator?.id).then(
        (request) => runCommand("delegate", request),
        (error: Error) => void toast.error(t("plannedWork.actionFailed"), { description: error.message }),
      );
    },
    reply: (item) => {
      const possible = item.status === "in_review" || (item.status === "waiting" && !!item.execution_id);
      if (openReply && possible) openReply(item);
      else onItem(item.id);
    },
    pending: transition.isPending,
  };
}

const SMALL = "h-6 px-2 text-xs";

export function WorkActions({ item, index, onItem }: { item: PlannedWorkItem; index: WorkIndex; onItem: (id: string) => void }) {
  const { t } = useTranslation();
  const actions = useWorkActions(index, onItem);
  const execution = useTask(item.status === "accepted" ? "" : item.execution_id ?? "");
  if (item.status === "in_review") {
    return (
      <div className="flex flex-wrap items-center gap-1">
        <Button data-variant="solid" className={SMALL} disabled={actions.pending}
          data-agent-confirm={t("plannedWork.confirmAccept", { title: item.title })} onClick={() => actions.accept(item)}>
          {t("boardPlan.accept")}
        </Button>
        <Button className={SMALL} disabled={actions.pending} onClick={() => actions.reply(item)}>{t("plannedWork.requestChanges")}</Button>
      </div>
    );
  }
  if (item.status === "waiting" && item.execution_id && execution.data !== null) {
    return <Button data-variant="solid" className={SMALL} onClick={() => actions.reply(item)}>{t("plannedWork.reply")}</Button>;
  }
  if (canExecute(item)) {
    const label = item.kind === "task"
      ? t(item.execution_id ? "boardPlan.retry" : "boardPlan.delegate")
      : t(item.execution_id ? "plannedWork.coordinateAgain" : `plannedWork.coordinate.${item.kind}`);
    return <Button className={SMALL} onClick={() => actions.delegate(item)}>{label}</Button>;
  }
  const splits = item.kind !== "task" && item.status !== "accepted" && !index.items.some((work) => work.parent_id === item.id);
  return splits ? <SplitWork item={item} index={index} /> : null;
}

/** Quebra a feature ou o épico sem filhos: o editor do item, com o pedido pronto no assistente. */
function SplitWork({ item, index }: { item: PlannedWorkItem; index: WorkIndex }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button className={SMALL} onClick={() => setOpen(true)}>{t("boardPlan.split")}</Button>
      {open && (
        <PlannedWorkEditorDialog
          projectId={item.project_id}
          items={index.items.filter((work) => work.project_id === item.project_id)}
          item={item}
          question={t(`boardPlan.splitQuestion.${item.kind}`)}
          onOpenChange={setOpen}
          onSaved={(saved) => {
            setOpen(false);
            void saveWork(client, saved);
            toast.success(t("plannedWork.saved"));
          }}
        />
      )}
    </>
  );
}
