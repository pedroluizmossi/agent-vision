import { useId, useMemo, useRef, useState } from "react";
import { Link } from "@tanstack/react-router";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { toast } from "@ui-sdk/react/toast";
import { Tree, TreeGroup, TreeItem, TreeItemIndicator, TreeItemLabel } from "@ui-sdk/react/tree";
import { ChevronRightIcon, FolderIcon, PlayIcon, SquareKanbanIcon } from "lucide-react";
import { api, isTerminal, type PlannedWorkAction, type PlannedWorkItem, type Project } from "@/api";
import { PlannedWorkEditor } from "@/components/PlannedWorkEditor";
import { PlannedWorkExternal, PlannedWorkPolicies } from "@/components/PlannedWorkExternal";
import { StatusBadge } from "@/components/StatusBadge";
import { runCommand } from "@/lib/commands";
import { useProjects, useTask } from "@/lib/daemon";
import { count } from "@/lib/format";
import { plannedWorkKey, usePlannedWork, type DelegatePlannedWork } from "@/lib/planned-work";

interface WorkNode {
  value: string;
  label: string;
  work: PlannedWorkItem;
  children?: WorkNode[];
}

function WorkRows({ nodes }: { nodes: WorkNode[] }) {
  const { t } = useTranslation();
  return nodes.map(({ value, work, children }) => (
    <TreeItem key={value} value={value}>
      <TreeItemLabel className="min-w-0 gap-2">
        {children && <TreeItemIndicator><ChevronRightIcon aria-hidden /></TreeItemIndicator>}
        <span className="min-w-0 flex-1 truncate" title={work.title}>
          <span className="text-muted-fg text-xs">{t(`plannedWork.kind.${work.kind}`)} · </span>{work.title}
        </span>
        <span className="text-muted-fg shrink-0 text-xs">{t(`plannedWork.status.${work.status}`)}</span>
      </TreeItemLabel>
      {children && <TreeGroup><WorkRows nodes={children} /></TreeGroup>}
    </TreeItem>
  ));
}

export function ProjectBacklog({ projectId }: { projectId: string }) {
  const { t } = useTranslation();
  const projects = useProjects();
  const project = projects.data?.find((p) => p.id === projectId);
  const backlog = usePlannedWork(projectId, !!project);
  return (
    <section className="flex min-h-0 min-w-0 flex-col gap-5 overflow-y-auto px-4 py-6 md:px-8">
      <header className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h1 className="text-xl font-semibold">{t("plannedWork.title")}</h1>
          {project && <p className="text-muted-fg text-sm">{project.name}</p>}
        </div>
        {project && (
          <div className="flex flex-wrap gap-2">
            <PlannedWorkPolicies projectId={projectId} />
            <Button render={<Link to="/projects/$projectId" params={{ projectId }} />}>
              <FolderIcon aria-hidden /> {t("plannedWork.backToProject")}
            </Button>
            <Button render={<Link to="/board/$projectId" params={{ projectId }} />}>
              <SquareKanbanIcon aria-hidden /> {t("plannedWork.executionBoard")}
            </Button>
          </div>
        )}
      </header>
      {projects.isError && <p role="alert" className="text-failed text-sm">{projects.error.message}</p>}
      {projects.isSuccess && !project && <p className="text-muted-fg text-sm">{t("projectView.notFound")}</p>}
      {(projects.isPending || (project && backlog.isPending)) && (
        <p role="status" className="text-muted-fg text-sm">{t("plannedWork.loading")}</p>
      )}
      {backlog.isError && <p role="alert" className="text-failed text-sm">{backlog.error.message}</p>}
      {project && backlog.data && <BacklogWorkspace project={project} items={backlog.data} />}
    </section>
  );
}

function BacklogWorkspace({ project, items }: { project: Project; items: PlannedWorkItem[] }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [expanded, setExpanded] = useState(() => [...new Set(items.flatMap((item) => item.parent_id ? [item.parent_id] : []))]);
  const { byId, roots, children } = useMemo(() => {
    const indexed = new Map(items.map((item) => [item.id, item]));
    const nodes = new Map(items.map((work): [string, WorkNode] => [work.id, { value: work.id, label: work.title, work }]));
    const grouped = new Map<string, PlannedWorkItem[]>();
    const top: WorkNode[] = [];
    for (const node of nodes.values()) {
      const parent = node.work.parent_id ? nodes.get(node.work.parent_id) : undefined;
      if (!parent) top.push(node);
      else {
        (parent.children ??= []).push(node);
        const siblings = grouped.get(parent.value);
        if (siblings) siblings.push(node.work);
        else grouped.set(parent.value, [node.work]);
      }
    }
    return { byId: indexed, roots: top, children: grouped };
  }, [items]);
  const selected = (selectedId ? byId.get(selectedId) : undefined) ?? roots[0]?.work;
  const select = (item: PlannedWorkItem) => {
    const ancestors: string[] = [];
    for (let id = item.parent_id; id; id = byId.get(id)?.parent_id ?? null) ancestors.push(id);
    if (ancestors.length) setExpanded((current) => [...new Set([...current, ...ancestors])]);
    setSelectedId(item.id);
  };
  const save = (item: PlannedWorkItem) => {
    const key = plannedWorkKey(project.id);
    queryClient.setQueryData<PlannedWorkItem[]>(key, (old = []) =>
      old.some((entry) => entry.id === item.id)
        ? old.map((entry) => entry.id === item.id ? item : entry)
        : [...old, item],
    );
    void queryClient.invalidateQueries({ queryKey: key });
  };
  const saveEdit = (item: PlannedWorkItem) => {
    save(item);
    select(item);
    toast.success(t("plannedWork.saved"));
  };
  return (
    <div className="grid min-w-0 items-start gap-4 lg:grid-cols-[minmax(16rem,2fr)_minmax(0,3fr)]">
      <section aria-label={t("plannedWork.hierarchy")} className="border-line flex min-w-0 flex-col gap-3 rounded-lg border p-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-sm font-semibold">{t("plannedWork.hierarchy")}</h2>
          <PlannedWorkEditor projectId={project.id} items={items} onSaved={saveEdit} />
        </div>
        {items.length ? (
          <Tree
            aria-label={t("plannedWork.hierarchy")}
            items={roots}
            value={selected?.id ?? null}
            onValueChange={setSelectedId}
            expanded={expanded}
            onExpandedChange={setExpanded}
            expandOnPress={false}
          >
            <WorkRows nodes={roots} />
          </Tree>
        ) : <p className="text-muted-fg text-sm">{t("plannedWork.empty")}</p>}
      </section>
      {selected && (
        <WorkDetails
          key={selected.id}
          item={selected}
          project={project}
          items={items}
          byId={byId}
          children={children.get(selected.id) ?? []}
          onChange={save}
          onEdit={saveEdit}
          onSelect={select}
        />
      )}
    </div>
  );
}

function WorkDetails({ item, project, items, byId, children, onChange, onEdit, onSelect }: {
  item: PlannedWorkItem;
  project: Project;
  items: PlannedWorkItem[];
  byId: Map<string, PlannedWorkItem>;
  children: PlannedWorkItem[];
  onChange: (item: PlannedWorkItem) => void;
  onEdit: (item: PlannedWorkItem) => void;
  onSelect: (item: PlannedWorkItem) => void;
}) {
  const { t } = useTranslation();
  const titleId = useId();
  const heading = useRef<HTMLHeadingElement>(null);
  const [integrated, setIntegrated] = useState(false);
  const transition = useMutation({
    mutationFn: (action: PlannedWorkAction) => api.transitionPlannedWork(project.id, item.id, {
      action,
      ...(action === "accept" && item.integration_required && { integrated }),
    }),
    onSuccess: (work) => {
      onChange(work);
      setIntegrated(false);
      heading.current?.focus();
      toast.success(t(`plannedWork.transitionDone.${work.status}`));
    },
  });
  const dependencies = item.dependencies.map((id) => ({ id, work: byId.get(id) }));
  const blocked = dependencies.some(({ work }) => work?.status !== "accepted");
  const acceptedChildren = children.filter((work) => work.status === "accepted").length;
  const canReview = item.status === "in_review";
  const showAccept = canReview || (!item.execution_id && (item.status === "open" || item.status === "in_progress"));
  return (
    <section aria-labelledby={titleId} className="border-line flex min-w-0 flex-col gap-4 rounded-lg border p-4">
      <header className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <h2 id={titleId} ref={heading} tabIndex={-1} className="text-base font-semibold wrap-anywhere">{item.title}</h2>
          <p className="text-muted-fg text-xs">{t(`plannedWork.kind.${item.kind}`)} · {t(`plannedWork.status.${item.status}`)}</p>
        </div>
        {item.status !== "accepted" && <PlannedWorkEditor projectId={project.id} items={items} item={item} onSaved={onEdit} />}
      </header>
      {item.description && <p className="text-sm whitespace-pre-wrap wrap-anywhere">{item.description}</p>}
      {children.length > 0 && (
        <p className="text-muted-fg text-sm">
          {t("plannedWork.childrenProgress", { accepted: count(acceptedChildren), total: count(children.length) })}
        </p>
      )}
      <div className="grid gap-4 md:grid-cols-2">
        <TextList title={t("plannedWork.criteria")} values={item.criteria} empty={t("plannedWork.noCriteria")} />
        <div className="min-w-0">
          <h3 className="text-sm font-medium">{t("plannedWork.dependencies")}</h3>
          {dependencies.length ? (
            <ul className="mt-1 flex flex-col gap-1">
              {dependencies.map(({ id, work }) => (
                <li key={id} className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-sm">
                  {work ? (
                    <>
                      <Button data-variant="ghost" className="h-auto max-w-full px-1 py-0.5" onClick={() => onSelect(work)}>
                        <span className="truncate" title={work.title}>{work.title}</span>
                      </Button>
                      <span className="text-muted-fg text-xs">{t(`plannedWork.status.${work.status}`)}</span>
                    </>
                  ) : <span className="text-muted-fg">{t("plannedWork.unavailableDependency", { id })}</span>}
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
        {showAccept && acceptedChildren < children.length && <p className="text-muted-fg text-sm">{t("plannedWork.childrenBlock")}</p>}
        {showAccept && item.integration_required && (
          <Field className="flex-row items-center gap-2">
            <Checkbox checked={integrated} onCheckedChange={(value) => setIntegrated(value === true)}><CheckboxIndicator /></Checkbox>
            <FieldLabel>{t("plannedWork.confirmIntegration")}</FieldLabel>
          </Field>
        )}
        <div className="flex flex-wrap gap-2">
          {showAccept && (
            <Button data-variant="solid" data-agent-confirm={t("plannedWork.confirmAccept", { title: item.title })}
              disabled={transition.isPending || blocked || acceptedChildren < children.length || (item.integration_required && !integrated)}
              onClick={() => transition.mutate("accept")}>
              {t("plannedWork.accept")}
            </Button>
          )}
          {canReview && (
            <Button disabled={transition.isPending} onClick={() => transition.mutate("request_changes")}>
              {t("plannedWork.requestChanges")}
            </Button>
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
      {item.kind === "task" && <WorkExecution item={item} blocked={blocked} />}
      <PlannedWorkExternal item={item} />
    </section>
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

function WorkExecution({ item, blocked }: { item: PlannedWorkItem; blocked: boolean }) {
  const { t } = useTranslation();
  const execution = useTask(item.execution_id ?? "");
  const canDelegate = !blocked && item.status !== "accepted" && item.status !== "in_review" &&
    (!item.execution_id || (execution.isSuccess && (!execution.data || isTerminal(execution.data.status))));
  return (
    <div className="border-line flex flex-col gap-2 border-t pt-3">
      <h3 className="text-sm font-medium">{t("plannedWork.execution")}</h3>
      {execution.data ? (
        <div className="flex flex-wrap items-center gap-2">
          <StatusBadge status={execution.data.status} />
          <Button render={<Link to="/tasks/$taskId" params={{ taskId: execution.data.id }} />}>
            {t("plannedWork.viewExecution")}
          </Button>
        </div>
      ) : <p className="text-muted-fg text-sm" role="status">
        {item.execution_id ? t(execution.isPending ? "plannedWork.loadingExecution" : "plannedWork.missingExecution") : t("plannedWork.noExecution")}
      </p>}
      {canDelegate && (
        <Button className="self-start" onClick={() => runCommand("delegate", {
          kind: "planned-work",
          projectId: item.project_id,
          id: item.id,
          title: item.title,
          prompt: [item.title, item.description, item.criteria.length > 0 ?
            `${t("plannedWork.criteria")}:\n${item.criteria.map((criterion) => `- ${criterion}`).join("\n")}` : ""].filter(Boolean).join("\n\n"),
        } satisfies DelegatePlannedWork)}>
          <PlayIcon aria-hidden /> {t(item.execution_id ? "plannedWork.delegateAgain" : "plannedWork.delegate")}
        </Button>
      )}
    </div>
  );
}
