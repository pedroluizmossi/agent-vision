import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "@ui-sdk/react/toast";
import { api, type PlannedWorkItem } from "@/api";
import { invalidateActions, runAction, useActionHandler } from "@/lib/actions";
import { plannedOf, type PlannedTarget } from "@/lib/actions/planned";
import { usePresets } from "@/lib/daemon";
import { coordinatorPreset } from "@/lib/delegate-form";
import { awaitsIntegration, delegateRequest, saveWork } from "@/lib/planned-work";
import { useUserSettings } from "@/lib/settings-context";
import { MarkDone } from "./board/plan/MarkDone";
import { ReplyDialog } from "./board/plan/WorkReply";
import { copyText } from "./menus/ActionMenu";
import { PlannedWorkEditorDialog } from "./PlannedWorkEditor";

type Modal =
  | { kind: "reply"; target: PlannedTarget }
  | { kind: "done"; target: PlannedTarget }
  | { kind: "editor"; mode: "split" | "criteria" | "edit" | "child"; target: PlannedTarget };

/** Quem executa as ações de item planejado (`lib/actions/planned.ts`), montado uma vez no shell. */
export function PlannedWorkActionHost() {
  const { t, i18n } = useTranslation();
  const navigate = useNavigate();
  const client = useQueryClient();
  const settings = useUserSettings();
  const coordinator = coordinatorPreset(usePresets().data ?? [], settings.coordinatorPreset);
  const [modal, setModal] = useState<Modal>();
  const [busy, setBusy] = useState<ReadonlySet<string>>(new Set());
  useEffect(() => { invalidateActions(); }, [busy]);

  const transition = (item: PlannedWorkItem, body: Parameters<typeof api.transitionPlannedWork>[2]) => {
    setBusy((prev) => new Set(prev).add(item.id));
    return api.transitionPlannedWork(item.project_id, item.id, body).then((saved) => {
      void saveWork(client, saved);
      toast.success(t(`plannedWork.transitionDone.${saved.status}`));
    }, (error: Error) => void toast.error(t("plannedWork.actionFailed"), { description: error.message }))
      .finally(() => setBusy((prev) => {
        const next = new Set(prev);
        next.delete(item.id);
        return next;
      }));
  };
  const idle = (ctx: Parameters<typeof plannedOf>[0]) => { const x = plannedOf(ctx); return !!x && !busy.has(x.item.id); };
  // A lista abaixo é fixa: os hooks rodam sempre na mesma ordem.
  const handle = (id: string, run: (target: PlannedTarget) => unknown, guard = false) =>
    useActionHandler(id, (ctx) => {
      const target = plannedOf(ctx);
      if (!target) return false;
      void run(target);
    }, guard ? idle : undefined);

  // Fora do quadro, abrir leva ao Plano do projeto; o quadro aberto assume e abre o item onde está.
  handle("planned.open", ({ item }) => navigate({
    to: "/board/$projectId", params: { projectId: item.project_id }, search: { view: "plan", item: item.id },
  }));
  handle("planned.copyId", ({ item }) => copyText(item.id));
  handle("planned.accept", ({ item, integrated }) =>
    transition(item, { action: "accept", ...(awaitsIntegration(item) && { integrated: !!integrated }) }), true);
  handle("planned.requestChanges", (target) => setModal({ kind: "reply", target }));
  handle("planned.reply", (target) => setModal({ kind: "reply", target }));
  handle("planned.execute", ({ item }) =>
    delegateRequest(item, i18n.resolvedLanguage?.startsWith("pt") ? "pt" : "en", coordinator?.id).then(
      (request) => runAction("tasks.delegate", request),
      (error: Error) => void toast.error(t("plannedWork.actionFailed"), { description: error.message }),
    ));
  handle("planned.split", (target) => setModal({ kind: "editor", mode: "split", target }));
  handle("planned.criteria", (target) => setModal({ kind: "editor", mode: "criteria", target }));
  handle("planned.edit", (target) => setModal({ kind: "editor", mode: "edit", target }));
  handle("planned.child", (target) => setModal({ kind: "editor", mode: "child", target }));
  handle("planned.markDone", (target) => setModal({ kind: "done", target }), true);
  handle("planned.reopen", ({ item }) => transition(item, { action: "reopen" }), true);

  const dismiss = () => setModal(undefined);
  if (!modal) return null;
  const { item, index } = modal.target;
  if (modal.kind === "reply") return <ReplyDialog key={item.id} item={item} onClose={dismiss} />;
  if (modal.kind === "done") {
    return <MarkDone item={item} disabled={busy.has(item.id)} dismiss={dismiss}
      onConfirm={(integrated) => void transition(item, { action: "accept", ...(item.integration_required && { integrated }) })} />;
  }
  const mode = modal.mode;
  const question = mode === "split" ? t(`boardPlan.splitQuestion.${item.kind}`)
    : mode === "criteria" ? t("plannedWork.criteriaQuestion") : undefined;
  return <PlannedWorkEditorDialog projectId={item.project_id}
    items={index.items.filter((work) => work.project_id === item.project_id)}
    item={mode === "child" ? undefined : item} parentItem={mode === "child" ? item : undefined}
    question={question}
    onOpenChange={(next) => { if (!next) dismiss(); }}
    onSaved={(saved) => {
      dismiss();
      void saveWork(client, saved);
      toast.success(t("plannedWork.saved"));
    }} />;
}
