// A árvore épico › feature › tarefa. As linhas têm botões próprios, então são listas aninhadas com
// disclosure (um `treeitem` não pode ter controles dentro); as setas andam entre os títulos.
import { useEffect, useMemo, useState, type KeyboardEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { toast } from "@ui-sdk/react/toast";
import { PlusIcon } from "lucide-react";
import type { PlannedWorkItem } from "@/api";
import { CreatePlannedWorkDialog, PlannedWorkEditor } from "@/components/PlannedWorkEditor";
import { PlannedWorkPolicies } from "@/components/PlannedWorkExternal";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useProjects } from "@/lib/daemon";
import { saveWork, useWorkIndex, useWorkOverview, workPath, workTree, type WorkTreeNode } from "@/lib/planned-work";
import type { BoardScreenProps } from "../board-screen";
import { workRow } from "./work-row";
import { PlanRow, type PlanRowContext } from "./PlanRow";
import { defineControl } from "@/lib/control-actions";

const createAction = defineControl("planView.create", "plannedWork.create");


interface PlanPrefs {
  collapsed: string[];
  accepted: boolean;
}

function readPrefs(raw: unknown): PlanPrefs {
  const value = (typeof raw === "object" && raw !== null ? raw : {}) as Partial<Record<keyof PlanPrefs, unknown>>;
  return {
    collapsed: Array.isArray(value.collapsed) ? value.collapsed.filter((id) => typeof id === "string") : [],
    accepted: value.accepted === true,
  };
}

/** Os projetos juntos têm épicos, features soltas e tarefas soltas, nessa ordem. */
const GROUPS = ["epic", "feature", "task"] as const;

export function PlanView({ projectId, q, itemId, onItem }: BoardScreenProps) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const overview = useWorkOverview();
  const index = useWorkIndex();
  const projects = useProjects();
  const [stored, setStored] = usePersistentState<unknown>("av.boardPlan", null);
  const prefs = useMemo(() => readPrefs(stored), [stored]);
  const [creating, setCreating] = useState(false);
  const collapsed = useMemo(() => new Set(prefs.collapsed), [prefs.collapsed]);
  const setCollapsed = (ids: Iterable<string>) =>
    setStored({ ...prefs, collapsed: [...ids].filter((id) => index.byId.has(id)) });
  // Um item aberto de fora (lateral, execução, paleta) abre os ramos até ele, uma vez por escolha.
  const [revealed, setRevealed] = useState<string>();
  const open = itemId ? index.byId.get(itemId) : undefined;
  if (open?.id !== revealed) {
    setRevealed(open?.id);
    const ancestors = open ? workPath(index, open).slice(0, -1).map(({ id }) => id) : [];
    if (ancestors.some((id) => collapsed.has(id))) setCollapsed([...collapsed].filter((id) => !ancestors.includes(id)));
  }
  useEffect(() => {
    if (revealed) workRow(revealed)?.scrollIntoView({ block: "nearest" });
  }, [revealed]);
  const tree = useMemo(
    () => workTree(index.items, projectId, { accepted: prefs.accepted, q, keep: itemId }),
    [index.items, projectId, prefs.accepted, q, itemId],
  );
  const names = useMemo(() => new Map((projects.data ?? []).map(({ id, name }) => [id, name])), [projects.data]);
  const missing = projectId && projects.isSuccess && !names.has(projectId);
  const toggle = (id: string) => {
    const next = new Set(collapsed);
    if (!next.delete(id)) next.add(id);
    setCollapsed(next);
  };
  const saved = (item: PlannedWorkItem) => {
    void saveWork(client, item);
    onItem(item.id);
    toast.success(t("plannedWork.saved"));
  };
  const context: PlanRowContext = {
    index,
    itemId,
    projectName: (id) => (projectId ? undefined : names.get(id)),
    // Com busca, tudo que foi achado aparece; os ramos fechados voltam ao limpar.
    isOpen: (id) => !!q || !collapsed.has(id),
    toggle: q ? undefined : toggle,
    onItem,
  };
  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    const target = event.target as HTMLElement;
    const id = target.dataset.workItem;
    if (!id || event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
    const rows = [...event.currentTarget.querySelectorAll<HTMLElement>("[data-work-item]")];
    const at = rows.indexOf(target);
    const branch = target.dataset.branch;
    const go = (row: HTMLElement | undefined) => row?.focus();
    switch (event.key) {
      case "ArrowDown": go(rows[at + 1]); break;
      case "ArrowUp": go(rows[at - 1]); break;
      case "Home": go(rows[0]); break;
      case "End": go(rows.at(-1)); break;
      case "ArrowRight":
        if (branch === "closed") context.toggle?.(id);
        else if (branch === "open") go(rows[at + 1]);
        break;
      case "ArrowLeft":
        if (branch === "open" && context.toggle) context.toggle(id);
        else go(rows.find((row) => row.dataset.workItem === target.dataset.parent));
        break;
      default: return;
    }
    event.preventDefault();
  };
  const groups = GROUPS.map((kind) => ({ kind, nodes: tree.filter(({ item }: WorkTreeNode) => item.kind === kind) }));
  return (
    <section aria-label={t("plannedWork.hierarchy")} className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-4 py-3 md:px-8">
      <div className="flex flex-wrap items-center gap-2">
        <p className="text-muted-fg min-w-0 flex-1 text-xs">{t("boardPlan.hint")}</p>
        <Field className="flex-row items-center gap-2">
          <Checkbox checked={prefs.accepted} onCheckedChange={(value) => setStored({ ...prefs, accepted: value === true })}><CheckboxIndicator /></Checkbox>
          <FieldLabel>{t("boardPlan.showAccepted")}</FieldLabel>
        </Field>
        {!missing && <PlannedWorkPolicies projectId={projectId} />}
        {projectId ? !missing && (
          <PlannedWorkEditor projectId={projectId} items={index.items.filter((item) => item.project_id === projectId)} onSaved={saved} />
        ) : (
          <>
            <Button data-variant="solid" {...createAction.button(() => setCreating(true), { disabled: !projects.data?.length })}>
              <PlusIcon aria-hidden /> {t("plannedWork.create")}
            </Button>
            <CreatePlannedWorkDialog open={creating} onOpenChange={setCreating} projects={projects.data ?? []} onSaved={saved} />
          </>
        )}
      </div>
      {overview.isError && <p role="alert" className="text-failed text-sm">{overview.error.message}</p>}
      {projects.isError && <p role="alert" className="text-failed text-sm">{projects.error.message}</p>}
      {missing ? <p className="text-muted-fg text-sm">{t("projectView.notFound")}</p>
        : overview.isPending ? <p role="status" className="text-muted-fg text-sm">{t("plannedWork.loading")}</p>
        : overview.data && tree.length === 0 && (
          <p className="text-muted-fg text-sm">{t(q ? "boardPlan.noMatch" : index.items.some((item) => !projectId || item.project_id === projectId) ? "boardPlan.allAccepted" : "plannedWork.empty")}</p>
        )}
      {!missing && (
        <div className="flex flex-col gap-4" onKeyDown={onKeyDown}>
          {groups.map(({ kind, nodes }) => nodes.length > 0 && (
            <div key={kind} className="min-w-0">
              {kind !== "epic" && <h2 className="text-muted-fg mb-1 text-xs font-medium">{t(`boardPlan.loose.${kind}`)}</h2>}
              <ul aria-label={t(`boardPlan.group.${kind}`)} className="border-line border-t">
                {nodes.map((node) => <PlanRow key={node.item.id} node={node} level={0} context={context} />)}
              </ul>
            </div>
          ))}
        </div>
      )}
    </section>
  );
}
