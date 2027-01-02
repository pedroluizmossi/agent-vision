import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useRouterState } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { toast } from "@ui-sdk/react/toast";
import { ClipboardListIcon, MinusIcon, RefreshCwIcon } from "lucide-react";
import { useElementAtLeast } from "@/hooks/use-element-width";
import { useNow } from "@/hooks/use-now";
import { useProjectWorkItems } from "@/hooks/use-project-work-items";
import { runAction } from "@/lib/actions";
import { cx } from "@/lib/cx";
import { useProjects, useRefreshWorkItems } from "@/lib/daemon";
import { toolWindows } from "@/lib/tool-windows";
import { NO_FILTERS, type ListFilters } from "@/lib/work-item-list";
import { sourceBrand, sourceName } from "@/lib/work-item-sources";
import { onWorkItemSelected, peekPendingWorkItem, useWorkItemsView, type WorkItemSelection } from "@/lib/work-items";
import { relative } from "@/lib/format";
import { boardCheck, unseenItems, useWorkWatch } from "@/lib/work-watch";
import { useDebounced } from "@/hooks/use-debounced";
import { WorkItemDetail } from "./work-items/WorkItemDetail";
import { WorkItemFilters } from "./work-items/WorkItemFilters";
import { WorkItemList } from "./work-items/WorkItemList";
import { ToolWindowMenu } from "./workbench/ToolWindowMenu";

const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";
/** A partir desta largura, lista e detalhe cabem lado a lado. */
const SPLIT_WIDTH = 720;

/**
 * A janela Work Items: os itens do projeto (as issues do repositório ou o board da fonte), agrupados
 * pela coluna do board, com as tarefas que saíram de cada um. Um item abre o detalhe, de onde se
 * delega com o item já escolhido.
 */
export function WorkItemsPanel() {
  const { t } = useTranslation();
  const projects = useProjects().data ?? [];
  const [view, update] = useWorkItemsView();

  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const routeProject = /^\/projects\/([^/]+)/.exec(pathname)?.[1] ?? null;
  const known = (id: string | null) => (id && projects.some((p) => p.id === id) ? id : null);
  const projectId = known(view.projectId) ?? known(routeProject) ?? projects[0]?.id ?? null;
  const project = projects.find((p) => p.id === projectId);

  const [query, setQuery] = useState("");
  const q = useDebounced(query.trim(), 300);
  const { sources, source, provider, filters, ready, items, list, summaries, tasksFailed, columns } = useProjectWorkItems(projectId, view, q);
  const refresh = useRefreshWorkItems();
  const now = useNow(30_000);
  const watch = useWorkWatch().data;
  const check = boardCheck(watch, provider, projectId);
  const fresh = unseenItems(watch, provider, projectId).size;

  // A Entrada e o painel da sprint do quadro abrem um item aqui; fechada, a janela lê a escolha ao montar (só olha no
  // render, que pode ser refeito; consome no efeito).
  const [chosen, setChosen] = useState<WorkItemSelection | null>(peekPendingWorkItem);
  useEffect(() => onWorkItemSelected(setChosen), []);
  // Vale só no lugar onde foi aberto: o projeto também muda com a tela, e o mesmo número noutro repositório é outro item.
  const selected = chosen && chosen.projectId === projectId && chosen.provider === provider ? chosen.id : null;
  const setSelected = (id: string | null) => setChosen(id && projectId ? { projectId, provider, id } : null);
  // Com espaço, a lista fica ao lado do item aberto; sem ele (ou sem medida), o item toma o lugar dela.
  const [body, wide] = useElementAtLeast<HTMLDivElement>(SPLIT_WIDTH, false);
  const showDetail = selected !== null && projectId !== null && source?.available === true;
  const beside = wide && showDetail;
  // Ao fechar o detalhe, o foco volta para o item de onde ele saiu.
  const [returnTo, setReturnTo] = useState<string | null>(null);
  // Tipos e tags são de cada fonte: não seguem para outro projeto nem outra fonte.
  const place = `${projectId} ${provider}`;
  const [filtered, setFiltered] = useState({ place, filters: NO_FILTERS });
  const local = filtered.place === place ? filtered.filters : NO_FILTERS;
  const setLocal = (filters: ListFilters) => setFiltered({ place, filters });

  return (
    <section
      aria-label={t("workItems.title")}
      data-brand={source && sourceBrand(source.provider)}
      className="bg-bg flex h-full min-h-0 flex-col"
    >
      <header className="border-line flex min-w-0 items-center gap-1 border-b px-2 py-1">
        <ClipboardListIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
        <h2 className="truncate px-1 text-sm font-medium">{t("workItems.title")}</h2>
        <div className="ms-auto flex shrink-0 items-center gap-1">
          <Button
            aria-label={t("workItems.refresh")}
            title={t("workItems.refresh")}
            onClick={() =>
              projectId &&
              refresh.mutate(
                { projectId, provider, q, filters },
                { onError: (e) => toast.error(t("workItems.loadError"), { description: e.message }) },
              )} disabled={!ready || refresh.isPending}
            className={ghost}
          >
            <RefreshCwIcon aria-hidden className={cx("size-4", refresh.isPending && "animate-spin motion-reduce:animate-none")} />
          </Button>
          <ToolWindowMenu id="workItems" />
          <Button aria-label={t("workItems.hide")} title={t("workItems.hide")} onClick={() => toolWindows.hide("workItems")} className={ghost}>
            <MinusIcon aria-hidden className="size-4" />
          </Button>
        </div>
      </header>

      {projects.length === 0 ? (
        <p className="text-muted-fg p-4 text-sm">{t("workItems.noProjects")}</p>
      ) : (
        <>
          {/* Ao lado do item, projeto, busca e filtros ficam só sobre a lista: a altura toda é do item. */}
          <div ref={body} className={cx("min-h-0 flex-1", beside ? "grid grid-cols-[20rem_minmax(0,1fr)]" : "flex flex-col")}>
            <div className={cx("flex min-h-0 min-w-0 flex-col", (!showDetail || wide) && "flex-1")}>
              <div className="border-line flex flex-col gap-2 border-b p-2">
                {projects.length > 1 && (
                  <Select
                    value={projectId}
                    onValueChange={(value) => {
                      if (typeof value !== "string") return;
                      update({ projectId: value, provider: null });
                      setSelected(null);
                      setLocal(NO_FILTERS);
                      setQuery("");
                    }}
                    items={projects.map((p) => ({ value: p.id, label: p.name }))}
                  >
                    <SelectTrigger aria-label={t("workItems.project")} className="min-w-0 justify-between text-sm">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      {projects.map((p) => (
                        <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                )}
                {(sources.data?.length ?? 0) > 1 && (
                  <SegmentedControl
                    aria-label={t("workItems.source")}
                    value={provider}
                    onValueChange={(next) => {
                      if (typeof next !== "string") return;
                      update({ provider: next });
                      setLocal(NO_FILTERS);
                      setSelected(null);
                    }}
                    className="w-full [&>button]:flex-1"
                  >
                    <SegmentedControlIndicator />
                    {sources.data!.map((s) => (
                      <SegmentedControlItem key={s.provider} value={s.provider}>
                        {sourceName(s.provider, s)}
                      </SegmentedControlItem>
                    ))}
                  </SegmentedControl>
                )}
                {ready && (!showDetail || wide) && (
                  <WorkItemFilters
                    query={query}
                    onQuery={setQuery}
                    view={view}
                    onView={update}
                    hasMine={!!source?.mine}
                    hasSprint={!!source?.sprint}
                    items={list}
                    filters={local}
                    hasFresh={fresh > 0}
                    onFilters={setLocal}
                  />
                )}
              </div>
              {(!showDetail || wide) && (
                <div className="min-h-0 flex-1 overflow-y-auto">
                  {sources.isPending ? null : !source ? (
                    <div className="text-muted-fg flex flex-col items-start gap-2 p-4 text-sm">
                      <p>{t("workItems.noSource", { project: project?.name ?? "" })}</p>
                      <Button className="h-auto px-2 py-1 text-xs" onClick={() => runAction("app.settings", { tab: "integrations" })}>
                        {t("workItems.openSettings")}
                      </Button>
                    </div>
                  ) : !source.available ? (
                    <p className="text-muted-fg p-4 text-sm">
                      {t("workItems.missingCli", { binary: source.binary, repo: source.label })}
                    </p>
                  ) : (
                    <>
                      {items.data && (
                        <p role="status" className="text-muted-fg flex flex-wrap gap-x-2 px-3 pt-2 text-xs">
                          <span>{t("workWatch.updated", { when: relative(new Date(items.dataUpdatedAt).toISOString(), now) })}</span>
                          {fresh > 0 && <span className="text-primary">{t("workWatch.freshCount", { count: fresh })}</span>}
                          {items.isError ? (
                            <span className="text-failed">{t("workWatch.stale", { error: items.error.message })}</span>
                          ) : check?.error && (
                            <span className="text-failed">{t("workWatch.watchError", { error: check.error })}</span>
                          )}
                        </p>
                      )}
                      {items.isError && !items.data ? (
                        <p role="alert" className="text-failed p-4 text-sm">{items.error.message}</p>
                      ) : items.isPending ? (
                        <p role="status" className="text-muted-fg p-4 text-sm">{t("workItems.searching")}</p>
                      ) : list.length === 0 ? (
                        <p className="text-muted-fg p-4 text-sm">{t("workItems.empty")}</p>
                      ) : projectId && (
                        <>
                        {tasksFailed && <p role="alert" className="text-failed px-3 py-2 text-sm">{t("workItems.tasksError")}</p>}
                        <WorkItemList
                          projectId={projectId}
                          provider={provider}
                          items={list}
                          filters={local}
                          onClearFilters={() => setLocal(NO_FILTERS)}
                          summaries={summaries}
                          columns={columns}
                          view={view}
                          showAssignees={!filters.mine}
                          onView={update}
                          searching={q !== ""}
                          selected={selected}
                          compact={beside}
                          focusItem={returnTo}
                          onFocused={() => setReturnTo(null)}
                          onOpen={setSelected}
                        />
                        </>
                      )}
                    </>
                  )}
                </div>
              )}
            </div>
                {showDetail && (
                  <div className={cx("min-h-0 min-w-0 flex-1 overflow-y-auto", beside && "border-line border-s")}>
                    <WorkItemDetail
                      key={`${place} ${selected}`}
                      projectId={projectId}
                      provider={provider}
                      id={selected}
                      source={source}
                      beside={beside}
                      onBack={() => {
                        setReturnTo(selected);
                        setSelected(null);
                      }}
                      onOpenItem={setSelected}
                    />
                  </div>
                )}
          </div>
        </>
      )}
    </section>
  );
}
