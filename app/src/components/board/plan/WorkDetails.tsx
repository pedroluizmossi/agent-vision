// O item por inteiro, dentro do painel: o que entregar, o aceite, as execuções e o vínculo externo.
import { useId, useMemo, useRef, useState } from "react";
import { Link } from "@tanstack/react-router";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle, AlertDialogTrigger,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { toast } from "@ui-sdk/react/toast";
import { PlayIcon } from "lucide-react";
import { api, type PlannedWorkAction, type PlannedWorkItem } from "@/api";
import { PlannedWorkEditor } from "@/components/PlannedWorkEditor";
import { PlannedWorkExternal } from "@/components/PlannedWorkExternal";
import { AgentChip, StatusBadge } from "@/components/StatusBadge";
import { WorkItemMarkdown } from "@/components/WorkItemMarkdown";
import { WORK_STATUS_TEXT } from "@/components/WorkTrail";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { cx } from "@/lib/cx";
import { useTask } from "@/lib/daemon";
import { count, dateTime } from "@/lib/format";
import { canExecute, descendantTasks, pendingDependencies, saveWork, type WorkIndex } from "@/lib/planned-work";
import { useWorkActions } from "./WorkActions";

export function WorkDetails({ item, index, onItem }: { item: PlannedWorkItem; index: WorkIndex; onItem: (id: string) => void }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const actions = useWorkActions(index, onItem);
  const execution = useTask(item.execution_id ?? "");
  const items = useMemo(() => index.items.filter((work) => work.project_id === item.project_id), [index.items, item.project_id]);
  const children = items.filter((work) => work.parent_id === item.id);
  const titleId = useId();
  const link = index.links.get(item.id);
  const heading = useRef<HTMLHeadingElement>(null);
  const [integrated, setIntegrated] = useState(false);
  // "Marcar como feita" confirma a integração no próprio diálogo, antes do estado atualizar.
  const confirmedOutside = useRef(false);
  const transition = useMutation({
    mutationFn: (action: PlannedWorkAction) => api.transitionPlannedWork(item.project_id, item.id, {
      action,
      ...(action === "accept" && item.integration_required && { integrated: integrated || confirmedOutside.current }),
    }),
    onSettled: () => { confirmedOutside.current = false; },
    onSuccess: (work) => {
      void saveWork(client, work);
      setIntegrated(false);
      heading.current?.focus();
      toast.success(t(`plannedWork.transitionDone.${work.status}`));
    },
  });
  const dependencies = item.dependencies.map((id) => ({ id, work: index.byId.get(id) }));
  const blocked = pendingDependencies(item, index.byId).length > 0;
  const acceptedChildren = children.filter((work) => work.status === "accepted").length;
  const canReview = item.status === "in_review";
  // Sem execução, aceitar é declarar que o trabalho foi feito fora: ação secundária, com confirmação.
  // Feature e épico com filhos vão para revisão sozinhos quando todos os filhos são aceitos.
  const manual = !canReview && !item.execution_id && (item.status === "open" || item.status === "in_progress") &&
    (item.kind === "task" || children.length === 0);
  return (
    <section aria-labelledby={titleId} className="flex min-w-0 flex-col gap-4 p-4">
      <header className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <h2 id={titleId} ref={heading} tabIndex={-1} className="text-base font-semibold wrap-anywhere">{item.title}</h2>
          <p className="text-muted-fg text-xs">{t(`plannedWork.kind.${item.kind}`)} · {t(`plannedWork.status.${item.status}`)}</p>
        </div>
        {item.status !== "accepted" && (
          <PlannedWorkEditor projectId={item.project_id} items={items} item={item} onSaved={(work) => {
            void saveWork(client, work);
            toast.success(t("plannedWork.saved"));
          }} />
        )}
      </header>
      {item.description && (
        <WorkItemMarkdown text={item.description} source={link ? { projectId: item.project_id, provider: link.provider, id: link.item } : null} />
      )}
      {children.length > 0 && (
        <div className="min-w-0">
          <h3 className="text-sm font-medium">{t("boardPlan.children")}</h3>
          <p className="text-muted-fg text-xs">
            {t("plannedWork.childrenProgress", { accepted: count(acceptedChildren), total: count(children.length) })}
          </p>
          <ul className="mt-1 flex flex-col gap-1">
            {children.map((work) => <li key={work.id}><WorkRef work={work} onItem={onItem} /></li>)}
          </ul>
        </div>
      )}
      <div className="flex flex-col gap-4">
        <TextList title={t("plannedWork.criteria")} values={item.criteria} empty={t("plannedWork.noCriteria")} />
        <div className="min-w-0">
          <h3 className="text-sm font-medium">{t("plannedWork.dependencies")}</h3>
          {dependencies.length ? (
            <ul className="mt-1 flex flex-col gap-1">
              {dependencies.map(({ id, work }) => (
                <li key={id} className="text-sm">
                  {work ? <WorkRef work={work} onItem={onItem} />
                    : <span className="text-muted-fg">{t("plannedWork.unavailableDependency", { id })}</span>}
                </li>
              ))}
            </ul>
          ) : <p className="text-muted-fg text-sm">{t("plannedWork.noDependencies")}</p>}
        </div>
      </div>
      {item.note && <div>
        <h3 className="text-sm font-medium">{t("plannedWork.note")}</h3>
        <p className="text-sm whitespace-pre-wrap wrap-anywhere">{item.note}</p>
      </div>}
      {item.evidence.length > 0 && <TextList title={t("plannedWork.evidence")} values={item.evidence} />}
      <div className="border-line flex flex-col gap-2 border-t pt-3">
        <h3 className="text-sm font-medium">{t("plannedWork.acceptance")}</h3>
        {(item.review_required || item.integration_required) && (
          <ul className="text-muted-fg list-inside list-disc text-sm">
            {item.review_required && <li>{t("plannedWork.requireReview")}</li>}
            {item.integration_required && <li>{t("plannedWork.requireIntegration")}</li>}
          </ul>
        )}
        {blocked && <p className="text-muted-fg text-sm">{t("plannedWork.blocked")}</p>}
        {item.execution_id && !canReview && item.status !== "accepted" && (
          <p className="text-muted-fg text-sm">{t("plannedWork.awaitDeclaration")}</p>
        )}
        {canReview && acceptedChildren < children.length && <p className="text-muted-fg text-sm">{t("plannedWork.childrenBlock")}</p>}
        {canReview && item.integration_required && (
          <Field className="flex-row items-center gap-2">
            <Checkbox checked={integrated} onCheckedChange={(value) => setIntegrated(value === true)}><CheckboxIndicator /></Checkbox>
            <FieldLabel>{t("plannedWork.confirmIntegration")}</FieldLabel>
          </Field>
        )}
        <div className="flex flex-wrap gap-2">
          {canReview && (
            <Button data-variant="solid" data-agent-confirm={t("plannedWork.confirmAccept", { title: item.title })}
              disabled={transition.isPending || blocked || acceptedChildren < children.length || (item.integration_required && !integrated)}
              onClick={() => transition.mutate("accept")}>
              {t("plannedWork.accept")}
            </Button>
          )}
          {canReview && (
            <Button disabled={transition.isPending} onClick={() => actions.reply(item)}>
              {t("plannedWork.requestChanges")}
            </Button>
          )}
          {item.status === "waiting" && item.execution_id && execution.data !== null && (
            <Button data-variant="solid" onClick={() => actions.reply(item)}>{t("plannedWork.reply")}</Button>
          )}
          {manual && (
            <MarkDone item={item} disabled={transition.isPending || blocked} onConfirm={(integratedOutside) => {
              confirmedOutside.current = integratedOutside;
              transition.mutate("accept");
            }} />
          )}
          {item.status === "accepted" && (
            <Button data-agent-confirm={t("plannedWork.confirmReopen", { title: item.title })} disabled={transition.isPending}
              onClick={() => transition.mutate("reopen")}>
              {t("plannedWork.reopen")}
            </Button>
          )}
        </div>
        {transition.isError && <p role="alert" className="text-failed text-sm">{transition.error.message}</p>}
      </div>
      <WorkExecution item={item} index={index} onDelegate={actions.delegate} />
      <PlannedWorkExternal item={item} />
    </section>
  );
}

function WorkRef({ work, onItem }: { work: PlannedWorkItem; onItem: (id: string) => void }) {
  const { t } = useTranslation();
  return (
    <span className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-sm">
      <Button data-variant="ghost" className="h-auto max-w-full px-1 py-0.5" onClick={() => onItem(work.id)}>
        <span className="truncate" title={work.title}>{work.title}</span>
      </Button>
      <span className={cx("text-xs", WORK_STATUS_TEXT[work.status])}>{t(`plannedWork.status.${work.status}`)}</span>
    </span>
  );
}

function TextList({ title, values, empty }: { title: string; values: string[]; empty?: string }) {
  return (
    <div className="min-w-0">
      <h3 className="text-sm font-medium">{title}</h3>
      {values.length ? (
        <ul className="list-disc ps-4 text-sm wrap-anywhere">
          {[...new Set(values)].map((value) => <li key={value}>{value}</li>)}
        </ul>
      ) : <p className="text-muted-fg text-sm">{empty}</p>}
    </div>
  );
}

/** Aceite sem execução: o usuário afirma que o trabalho foi feito fora do agent-vision. */
function MarkDone({ item, disabled, onConfirm }: { item: PlannedWorkItem; disabled: boolean; onConfirm: (integrated: boolean) => void }) {
  const { t } = useTranslation();
  const [integrated, setIntegrated] = useState(false);
  const description = t("plannedWork.markDoneDescription");
  return (
    <AlertDialog onOpenChange={() => setIntegrated(false)}>
      <AlertDialogTrigger data-variant="ghost" disabled={disabled}>{t("plannedWork.markDone")}</AlertDialogTrigger>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle>{t("plannedWork.markDoneQuestion", { title: item.title })}</AlertDialogTitle>
        <AlertDialogDescription>{description}</AlertDialogDescription>
        {item.integration_required && (
          <Field className="flex-row items-center gap-2">
            <Checkbox checked={integrated} onCheckedChange={(value) => setIntegrated(value === true)}><CheckboxIndicator /></Checkbox>
            <FieldLabel>{t("plannedWork.confirmIntegration")}</FieldLabel>
          </Field>
        )}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("projects.cancel")}</AlertDialogClose>
          <AlertDialogClose data-variant="solid" value="confirm" data-agent-confirm={description}
            disabled={item.integration_required && !integrated} onClick={() => onConfirm(integrated)}>
            {t("plannedWork.markDoneConfirm")}
          </AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function WorkExecution({ item, index, onDelegate }: { item: PlannedWorkItem; index: WorkIndex; onDelegate: (item: PlannedWorkItem) => void }) {
  const { t } = useTranslation();
  const coordinates = item.kind !== "task";
  const recorded = index.executionsOf.get(item.id) ?? [];
  const all = item.execution_id && !recorded.includes(item.execution_id) ? [...recorded, item.execution_id] : recorded;
  const label = item.execution_id
    ? t(coordinates ? "plannedWork.coordinateAgain" : "plannedWork.delegateAgain")
    : t(coordinates ? `plannedWork.coordinate.${item.kind}` : "plannedWork.delegate");
  return (
    <div className="border-line flex flex-col gap-2 border-t pt-3">
      <h3 className="text-sm font-medium">{t("boardPlan.executions")}</h3>
      {coordinates && (
        <p className="text-muted-fg text-sm">
          {t(descendantTasks(item, index.items).length ? "plannedWork.coordinateHint" : "plannedWork.coordinateEmpty")}
        </p>
      )}
      {all.length ? (
        <ul className="flex flex-col gap-1.5">
          {all.toReversed().map((id) => <li key={id}><Attempt id={id} current={id === item.execution_id} /></li>)}
        </ul>
      ) : <p className="text-muted-fg text-sm" role="status">{t("plannedWork.noExecution")}</p>}
      {canExecute(item) && (
        <Button className="self-start" data-variant={item.execution_id ? undefined : "solid"} onClick={() => onDelegate(item)}>
          <PlayIcon aria-hidden /> {label}
        </Button>
      )}
    </div>
  );
}

function Attempt({ id, current }: { id: string; current: boolean }) {
  const { t } = useTranslation();
  const { data: task, isPending, isError, error } = useTask(id);
  const mode = useCostDisplay();
  if (isError && !task) return <p role="alert" className="text-failed text-sm">{error.message}</p>;
  if (!task) {
    return <p role="status" className="text-muted-fg text-sm">{t(isPending ? "plannedWork.loadingExecution" : "plannedWork.missingExecution")}</p>;
  }
  const cost = costText(taskParts(task), mode);
  return (
    <div className="border-line flex min-w-0 flex-col gap-1 rounded-lg border px-2 py-1.5">
      <div className="flex flex-wrap items-center gap-2">
        <AgentChip agent={task.agent} />
        <StatusBadge status={task.status} />
        {current && <span className="text-muted-fg text-xs">{t("boardPlan.currentExecution")}</span>}
        <Link to="/tasks/$taskId" params={{ taskId: id }} className="text-primary ms-auto text-xs underline-offset-2 hover:underline">
          {t("plannedWork.viewExecution")}
        </Link>
      </div>
      <p className="text-muted-fg text-xs tabular-nums">{[dateTime(task.created_at), cost].filter(Boolean).join(" · ")}</p>
    </div>
  );
}
