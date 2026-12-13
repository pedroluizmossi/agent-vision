// A ação principal de um item planejado, pequena, para a linha do Plano e o cartão do Trabalho. O estado
// é do daemon: tudo aqui só pede a ação.
import { MenuItem } from "@ui-sdk/react/menu";
import { ActionContent, ContextRoot, copyText } from "@/components/menus/ActionMenu";
import { MarkDone, canMarkDone } from "./MarkDone";
import { useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { api, type PlannedWorkItem } from "@/api";
import { PlannedWorkEditorDialog } from "@/components/PlannedWorkEditor";
import { runAction } from "@/lib/actions";
import { usePresets, useTask } from "@/lib/daemon";
import { coordinatorPreset } from "@/lib/delegate-form";
import { canExecute, childrenAccepted, delegateRequest, pendingDependencies, saveWork, type WorkIndex } from "@/lib/planned-work";
import { useUserSettings } from "@/lib/settings-context";
import { useWorkReply } from "./WorkReply";
import { defineControl } from "@/lib/control-actions";

const acceptAction = defineControl("plannedWork.accept", "boardPlan.accept");
const replyAction = defineControl("plannedWork.reply", "plannedWork.reply");
const executeAction = defineControl("plannedWork.execute", "boardPlan.delegate");
const splitAction = defineControl("workActions.split", "boardPlan.split");
const editAction = defineControl("workActions.edit", "plannedWork.edit");
const childAction = defineControl("workActions.child", "contextMenu.child");
const markDoneAction = defineControl("workActions.markDone", "plannedWork.markDone");
const reopenAction = defineControl("workActions.reopen", "plannedWork.reopen");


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
        (request) => runAction("tasks.delegate", request),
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

type WorkProps = { item: PlannedWorkItem; index: WorkIndex; onItem: (id: string) => void };

export function WorkActions({ item, index, onItem, menu }: WorkProps & { menu?: (action: "split") => void }) {
  const { t } = useTranslation();
  const actions = useWorkActions(index, onItem);
  const execution = useTask(item.status === "accepted" ? "" : item.execution_id ?? "");
  const command = (action: typeof acceptAction, label: string, run: () => void, solid = false, confirm?: string) => {
    const binding = action.bind(run, { disabled: actions.pending, confirm });
    return menu ? <MenuItem {...binding.item}>{label}</MenuItem>
      : <Button {...binding.button} data-variant={solid ? "solid" : undefined} className={SMALL}>{label}</Button>;
  };
  if (item.status === "in_review") {
    const controls = <>
      {command(acceptAction, t("boardPlan.accept"), () => actions.accept(item), true, t("plannedWork.confirmAccept", { title: item.title }))}
      {command(replyAction, t("plannedWork.requestChanges"), () => actions.reply(item))}
    </>;
    return menu ? controls : <div className="flex flex-wrap items-center gap-1">{controls}</div>;
  }
  if (item.status === "waiting" && item.execution_id && execution.data !== null) {
    return command(replyAction, t("plannedWork.reply"), () => actions.reply(item), true);
  }
  if (canExecute(item)) {
    const label = item.kind === "task"
      ? t(item.execution_id ? "boardPlan.retry" : "boardPlan.delegate")
      : t(item.execution_id ? "plannedWork.coordinateAgain" : `plannedWork.coordinate.${item.kind}`);
    return command(executeAction, label, () => actions.delegate(item));
  }
  const splits = item.kind !== "task" && item.status !== "accepted" && !index.items.some((work) => work.parent_id === item.id);
  if (menu) return splits ? <MenuItem {...splitAction.item(() => menu("split"))}>{t("boardPlan.split")}</MenuItem> : null;
  return splits ? <SplitWork item={item} index={index} /> : null;
}

/** Quebra a feature ou o épico sem filhos: o editor do item, com o pedido pronto no assistente. */
function SplitWork({ item, index }: { item: PlannedWorkItem; index: WorkIndex }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button className={SMALL} {...splitAction.button(() => setOpen(true))}>{t("boardPlan.split")}</Button>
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

export function WorkMenu({ children, ...props }: WorkProps & { children: React.ReactNode }) {
  return <ContextRoot content={(open) => <WorkContent {...props} open={open} />}>{children}</ContextRoot>;
}

function WorkContent({ item, index, onItem, open }: WorkProps & { open: boolean }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [editor, setEditor] = useState<"split" | "edit" | "child">();
  const [done, setDone] = useState(false);
  const children = index.items.filter((work) => work.parent_id === item.id);
  const transition = useMutation({
    mutationFn: (action: "reopen" | boolean) => api.transitionPlannedWork(item.project_id, item.id,
      action === "reopen" ? { action } : { action: "accept", integrated: action }),
    onSuccess: (saved) => {
      void saveWork(client, saved);
      toast.success(t(`plannedWork.transitionDone.${saved.status}`));
    },
    onError: (error) => toast.error(t("plannedWork.actionFailed"), { description: error.message }),
  });
  return <>
    <ActionContent open={open} target={{ kind: "work", id: item.id, open: () => onItem(item.id), copy: copyText }} extra={<>
      <WorkActions item={item} index={index} onItem={onItem} menu={setEditor} />
      <MenuItem {...editAction.item(() => setEditor("edit"))}>{t("plannedWork.edit")}</MenuItem>
      {item.kind !== "task" && item.status !== "accepted" &&
        <MenuItem {...childAction.item(() => setEditor("child"))}>{t("contextMenu.child")}</MenuItem>}
      {canMarkDone(item, children.length) &&
        <MenuItem
          {...markDoneAction.item(() => setDone(true), { disabled: transition.isPending || pendingDependencies(item, index.byId).length > 0 })}>{t("plannedWork.markDone")}</MenuItem>}
      {item.status === "accepted" &&
        <MenuItem
          {...reopenAction.item(() => transition.mutate("reopen"), { disabled: transition.isPending, confirm: t("plannedWork.confirmReopen", { title: item.title }) })}>{t("plannedWork.reopen")}</MenuItem>}
    </>} />
    {done && <MarkDone item={item} disabled={transition.isPending} dismiss={() => setDone(false)}
      onConfirm={(integrated) => transition.mutate(integrated)} />}
    {editor && <PlannedWorkEditorDialog projectId={item.project_id}
      items={index.items.filter((work) => work.project_id === item.project_id)}
      item={editor === "child" ? undefined : item} parentItem={editor === "child" ? item : undefined}
      question={editor === "split" ? t(`boardPlan.splitQuestion.${item.kind}`) : undefined}
      onOpenChange={(next) => { if (!next) setEditor(undefined); }}
      onSaved={(saved) => {
        setEditor(undefined);
        void saveWork(client, saved);
        toast.success(t("plannedWork.saved"));
      }} />}
  </>;
}
