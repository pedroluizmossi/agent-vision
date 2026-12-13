// O board da fonte embaixo do Trabalho: só leitura, na ordem das colunas dela.
import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { XIcon } from "lucide-react";
import type { PlannedWorkItem, Project, WorkItem } from "@/api";
import { StatusBadge } from "@/components/StatusBadge";
import { WORK_STATUS_TEXT } from "@/components/WorkTrail";
import { ProviderIcon, SourceTasksBadge, workItemNumber } from "@/components/WorkItems";
import { useProjectWorkItems } from "@/hooks/use-project-work-items";
import { cx } from "@/lib/cx";
import { useTask } from "@/lib/daemon";
import type { WorkIndex } from "@/lib/planned-work";
import { toolWindows } from "@/lib/tool-windows";
import { sourceBoardTitle, sourceBrand, sourceName } from "@/lib/work-item-sources";
import { groupWorkItems, orderColumns, selectWorkItem, useWorkItemsView, type SourceTasksSummary } from "@/lib/work-items";
import { count } from "@/lib/format";
import { defineControl } from "@/lib/control-actions";

const closeAction = defineControl("sprintPanel.close", "boardWork.sprint.close");
const openAction = defineControl("sprintPanel.open", "contextMenu.actions");


export function SprintPanel({ projectId: boardProject, projects, index, onItem, onClose }: {
  projectId?: string;
  projects: Project[];
  index: WorkIndex;
  onItem: (id: string | null) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const [view, update] = useWorkItemsView();
  const known = (id: string | null | undefined) => (id && projects.some((p) => p.id === id) ? id : null);
  const projectId = known(boardProject) ?? known(view.projectId) ?? projects[0]?.id ?? null;
  // O painel é o board da sprint: o filtro de sprint da Entrada não o muda.
  const { sources, source, provider, items, list, summaries, columns } = useProjectWorkItems(projectId, { ...view, sprint: true });
  const byUrl = useMemo(() => new Map([...index.links.values()].map((link) => [link.url, link.item_id])), [index]);
  const groups = orderColumns(groupWorkItems(list), columns);
  const title = source?.sprint
    ? t("boardWork.sprint.of", { source: sourceName(t, provider, source) })
    : source ? sourceBoardTitle(t, provider, source) : t("boardWork.sprint.title");
  return (
    <section aria-label={title} data-brand={source && sourceBrand(provider)} className="flex h-full min-h-0 min-w-0 flex-col">
      <header className="flex min-w-0 flex-wrap items-center gap-2 px-4 py-1.5 md:px-8">
        {source && <ProviderIcon provider={provider} className="size-4" />}
        <h2 className="truncate text-sm font-semibold">{title}</h2>
        {source && <span className="text-muted-fg min-w-0 truncate text-xs">{source.label} · {t("boardWork.sprint.readOnly")}</span>}
        <div className="ms-auto flex items-center gap-1">
          {!boardProject && projects.length > 1 && (
            <Select
              value={projectId}
              onValueChange={(value) => typeof value === "string" && update({ projectId: value, provider: null })}
              items={projects.map((p) => ({ value: p.id, label: p.name }))}
            >
              <SelectTrigger aria-label={t("workItems.project")} className="h-auto min-w-32 justify-between py-1 text-xs"><SelectValue /></SelectTrigger>
              <SelectContent>{projects.map((p) => <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>)}</SelectContent>
            </Select>
          )}
          {(sources.data?.length ?? 0) > 1 && (
            <Select
              value={provider}
              onValueChange={(value) => typeof value === "string" && update({ provider: value })}
              items={sources.data!.map((s) => ({ value: s.provider, label: sourceName(t, s.provider, s) }))}
            >
              <SelectTrigger aria-label={t("workItems.source")} className="h-auto min-w-28 justify-between py-1 text-xs"><SelectValue /></SelectTrigger>
              <SelectContent>{sources.data!.map((s) => <SelectItem key={s.provider} value={s.provider}>{sourceName(t, s.provider, s)}</SelectItem>)}</SelectContent>
            </Select>
          )}
          <Button
            aria-label={t("boardWork.sprint.close")}
            title={t("boardWork.sprint.close")}
            {...closeAction.button(onClose)}
            className="text-muted-fg h-auto border-transparent bg-transparent p-1 shadow-none"
          >
            <XIcon aria-hidden className="size-4" />
          </Button>
        </div>
      </header>
      {sources.isPending && projectId ? null : sources.isError ? (
        <Message alert text={sources.error.message} />
      ) : !source ? (
        <Message text={t("boardWork.noSource")} />
      ) : !source.available ? (
        <Message text={t("workItems.missingCli", { binary: source.binary, repo: source.label })} />
      ) : items.isError ? (
        <Message alert text={items.error.message} />
      ) : items.isPending ? (
        <Message text={t("workItems.searching")} />
      ) : groups.length === 0 ? (
        <Message text={t("workItems.empty")} />
      ) : (
        <div className="flex min-h-0 flex-1 gap-3 overflow-x-auto px-4 pb-3 md:px-8">
          {groups.map((group) => {
            const name = group.name || t("workItems.noColumn");
            return (
              <section key={group.name} aria-label={name} className="bg-muted/40 flex min-h-0 min-w-48 flex-1 flex-col rounded-lg">
                <h3 className="flex items-center gap-2 px-3 pt-2 pb-1 text-sm font-medium">
                  <span className="truncate">{name}</span>
                  <span className="text-muted-fg ms-auto text-xs font-normal tabular-nums">{count(group.items.length)}</span>
                </h3>
                <ul className="m-1 flex min-h-0 flex-1 flex-col gap-1.5 overflow-y-auto p-1">
                  {group.items.map((item) => {
                    const planned = byUrl.get(item.url);
                    const work = planned ? index.byId.get(planned) : undefined;
                    return (
                      <SprintItem
                        key={item.id}
                        item={item}
                        work={work}
                        summary={summaries.get(item.id)}
                        onOpen={() => {
                          if (work) return onItem(work.id);
                          if (!projectId) return;
                          selectWorkItem({ projectId, provider, id: item.id });
                          toolWindows.show("workItems", { focus: true });
                        }}
                      />
                    );
                  })}
                </ul>
              </section>
            );
          })}
        </div>
      )}
    </section>
  );
}

function Message({ text, alert = false }: { text: string; alert?: boolean }) {
  return <p role={alert ? "alert" : "status"} className={cx("px-4 py-2 text-sm md:px-8", alert ? "text-failed" : "text-muted-fg")}>{text}</p>;
}

function SprintItem({ item, work, summary, onOpen }: {
  item: WorkItem;
  work: PlannedWorkItem | undefined;
  summary: SourceTasksSummary | undefined;
  onOpen: () => void;
}) {
  const { t } = useTranslation();
  const execution = useTask(work?.execution_id ?? "").data;
  return (
    <li>
      <button
        type="button"
        {...openAction.button(onOpen)}
        title={t(work ? "boardWork.sprint.openPlanned" : "itemsBoard.openItem")}
        className="border-line bg-bg hover:border-input flex w-full cursor-pointer flex-wrap items-center gap-x-2 gap-y-0.5 rounded-lg border px-2 py-1.5 text-start text-xs"
      >
        <span className="text-muted-fg shrink-0 tabular-nums">{workItemNumber(item)}</span>
        <span className="line-clamp-2 min-w-0 basis-full font-medium">{item.title}</span>
        {execution ? (
          <StatusBadge status={execution.status} />
        ) : work ? (
          <span className={cx("shrink-0 font-medium", WORK_STATUS_TEXT[work.status])}>{t(`plannedWork.status.${work.status}`)}</span>
        ) : summary && <SourceTasksBadge summary={summary} />}
      </button>
    </li>
  );
}
