import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { toast } from "@ui-sdk/react/toast";
import { CheckIcon, ChevronDownIcon } from "lucide-react";
import type { IntegrationProvider, WorkItem, WorkItemState } from "@/api";
import { cx } from "@/lib/cx";
import { useSetWorkItemState, useWorkItemStates } from "@/lib/daemon";
import { closesItem } from "@/lib/work-item-sources";
import { defineControl } from "@/lib/control-actions";

const currentAction = defineControl("workItemState.current", "workItems.state.current");
const confirmAction = defineControl("workItemState.confirm", "workItems.state.confirm");


/**
 * Muda o estado do item na origem: os estados vêm do daemon quando o menu abre (o atual marcado e
 * desabilitado); ir para um estado que fecha o item pede confirmação. O erro do daemon vira um aviso.
 * `items` vai num menu e `dialog` fora dele, que fecha antes da confirmação.
 */
export function useStateMenu({ projectId, provider, item, open }: {
  projectId: string;
  provider: IntegrationProvider;
  item: WorkItem;
  open: boolean;
}) {
  const { t } = useTranslation();
  const [confirming, setConfirming] = useState<WorkItemState | null>(null);
  const states = useWorkItemStates(projectId, provider, item.id, open);
  const change = useSetWorkItemState();
  const apply = (state: WorkItemState) =>
    change.mutate(
      { projectId, provider, id: item.id, state: state.id },
      {
        onSuccess: () => toast.success(t("workItems.state.changed", { state: state.label })),
        onError: (e) => toast.error(t("workItems.state.error"), { description: e.message }),
      },
    );
  const choose = (state: WorkItemState) => {
    if (state.current) return;
    if (closesItem(provider, state)) setConfirming(state);
    else apply(state);
  };
  const list = states.data ?? [];
  const items = states.isError ? (
    <p role="alert" className="text-failed max-w-64 px-2 py-1.5 text-sm">{states.error.message}</p>
  ) : states.isPending ? (
    <p role="status" className="av-shimmer text-muted-fg px-2 py-1.5 text-sm">{t("workItems.state.loading")}</p>
  ) : list.length === 0 ? (
    <p className="text-muted-fg px-2 py-1.5 text-sm">{t("workItems.state.none")}</p>
  ) : (
    list.map((state) => (
      <MenuItem key={state.id} {...currentAction.item(() => choose(state), { disabled: state.current })}>
        <CheckIcon aria-hidden className={cx("size-3.5", !state.current && "invisible")} />
        {state.label}
        {state.current && <span className="sr-only"> ({t("workItems.state.current")})</span>}
      </MenuItem>
    ))
  );
  const dialog = (
    <AlertDialog open={confirming !== null} onOpenChange={(next) => !next && setConfirming(null)}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <div className="space-y-1">
          <AlertDialogTitle className="text-lg font-semibold">
            {t("workItems.state.confirmTitle", { state: confirming?.label ?? "" })}
          </AlertDialogTitle>
          <AlertDialogDescription className="text-muted-fg text-sm">
            {t("workItems.state.confirmDescription", { title: item.title })}
          </AlertDialogDescription>
        </div>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("projects.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" {...confirmAction.button(() => confirming && apply(confirming))}>
            {t("workItems.state.confirm", { state: confirming?.label ?? "" })}
          </AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
  return { items, dialog, pending: change.isPending };
}

/** O botão do estado, no detalhe do item. */
export function StateMenu({ projectId, provider, item }: { projectId: string; provider: IntegrationProvider; item: WorkItem }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const state = useStateMenu({ projectId, provider, item, open });
  return (
    <>
      <Menu open={open} onOpenChange={setOpen}>
        <MenuTrigger
          disabled={state.pending}
          aria-label={t("workItems.state.change", { state: item.state ?? "" })}
          className="h-auto px-2.5 py-1 text-sm"
        >
          {/* Num `span`: o `web.css` trata `aria-label` com um único elemento filho como botão só de ícone. */}
          <span>{state.pending ? t("workItems.state.changing") : t("workItems.state.button")}</span>
          <ChevronDownIcon aria-hidden className="size-3.5" />
        </MenuTrigger>
        <MenuContent>{state.items}</MenuContent>
      </Menu>
      {state.dialog}
    </>
  );
}
