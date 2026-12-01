import { useEffect, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useRouterState } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import { Input } from "@ui-sdk/react/input";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { toast } from "@ui-sdk/react/toast";
import { Toggle } from "@ui-sdk/react/toggle";
import {
  ArrowLeftIcon,
  CalendarRangeIcon,
  CheckIcon,
  ChevronDownIcon,
  ClipboardListIcon,
  ExternalLinkIcon,
  MinusIcon,
  PaperclipIcon,
  RefreshCwIcon,
  SendIcon,
  UserIcon,
} from "lucide-react";
import type { IntegrationProvider, WorkItem, WorkItemRelative, WorkItemState } from "@/api";
import { useProjectWorkItems } from "@/hooks/use-project-work-items";
import { runCommand } from "@/lib/commands";
import { cx } from "@/lib/cx";
import { useProjects, useRefreshWorkItems, useSetWorkItemState, useWorkItemStates, workItemQuery } from "@/lib/daemon";
import { bytes, dateTime } from "@/lib/format";
import { openExternal } from "@/lib/links";
import { toolWindows } from "@/lib/tool-windows";
import { closesItem, itemNumber, sourceBrand, sourceName } from "@/lib/work-item-sources";
import {
  groupWorkItems,
  orderColumns,
  onWorkItemSelected,
  peekPendingWorkItem,
  useWorkItemsView,
  type SourceTasksSummary,
} from "@/lib/work-items";
import { StatusBadge } from "./StatusBadge";
import { ProviderIcon, SourceTasksBadge, delegateWorkItem, useDebounced, workItemNumber } from "./WorkItems";
import { WorkItemMarkdown } from "./WorkItemMarkdown";
import { ToolWindowMenu } from "./workbench/ToolWindowMenu";

const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";
const pressable = cx(ghost, "data-pressed:bg-muted data-pressed:text-fg");

function open(url: string, message: string) {
  openExternal(url).catch((e: Error) => toast.error(message, { description: e.message }));
}

/**
 * A janela Work Items: os itens do projeto (issues do GitHub ou o board do Azure DevOps), agrupados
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
  const { sources, source, provider, filters, ready, items, list, summaries, columns } = useProjectWorkItems(projectId, view, q);
  const refresh = useRefreshWorkItems();

  // A Entrada e o painel da sprint do quadro abrem um item aqui; fechada, a janela lê a escolha ao montar (só olha no
  // render, que pode ser refeito; consome no efeito).
  const [selected, setSelected] = useState<string | null>(() => peekPendingWorkItem()?.id ?? null);
  useEffect(() => onWorkItemSelected((selection) => setSelected(selection.id)), []);
  const qc = useQueryClient();
  const [delegating, setDelegating] = useState<string | null>(null);
  const delegateFromList = async (id: string) => {
    if (!projectId) return;
    setDelegating(id);
    try {
      delegateWorkItem(projectId, await qc.fetchQuery(workItemQuery(projectId, provider, id)));
    } catch (e) {
      toast.error(t("workItems.loadError"), { description: e instanceof Error ? e.message : undefined });
    } finally {
      setDelegating(null);
    }
  };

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
            disabled={!ready || refresh.isPending}
            onClick={() =>
              projectId &&
              refresh.mutate(
                { projectId, provider, q, filters },
                { onError: (e) => toast.error(t("workItems.loadError"), { description: e.message }) },
              )
            }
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
          <div className="border-line flex flex-col gap-2 border-b p-2">
            {projects.length > 1 && (
              <Select
                value={projectId}
                onValueChange={(value) => {
                  if (typeof value !== "string") return;
                  update({ projectId: value, provider: null });
                  setSelected(null);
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
                  setSelected(null);
                }}
                className="w-full [&>button]:flex-1"
              >
                <SegmentedControlIndicator />
                {sources.data!.map((s) => (
                  <SegmentedControlItem key={s.provider} value={s.provider}>
                    {sourceName(t, s.provider, s)}
                  </SegmentedControlItem>
                ))}
              </SegmentedControl>
            )}
            {ready && !selected && (
              <div className="flex items-center gap-1">
                <Input
                  type="search"
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  placeholder={t("workItems.placeholder")}
                  aria-label={t("workItems.search")}
                  spellCheck={false}
                  className="min-w-0 flex-1 text-sm"
                />
                <Toggle
                  pressed={view.mine}
                  onPressedChange={(mine) => update({ mine })}
                  aria-label={t("workItems.mine")}
                  title={t("workItems.mine")}
                  className={pressable}
                >
                  <UserIcon aria-hidden className="size-4" />
                </Toggle>
                {source?.sprint && (
                  <Toggle
                    pressed={view.sprint}
                    onPressedChange={(sprint) => update({ sprint })}
                    aria-label={t("workItems.sprint")}
                    title={t("workItems.sprint")}
                    className={pressable}
                  >
                    <CalendarRangeIcon aria-hidden className="size-4" />
                  </Toggle>
                )}
              </div>
            )}
          </div>

          <div className="min-h-0 flex-1 overflow-y-auto">
            {sources.isPending ? null : !source ? (
              <div className="text-muted-fg flex flex-col items-start gap-2 p-4 text-sm">
                <p>{t("workItems.noSource", { project: project?.name ?? "" })}</p>
                <Button className="h-auto px-2 py-1 text-xs" onClick={() => runCommand("settings", { tab: "integrations" })}>
                  {t("workItems.openSettings")}
                </Button>
              </div>
            ) : !source.available ? (
              <p className="text-muted-fg p-4 text-sm">
                {t("workItems.missingCli", { binary: source.binary, repo: source.label })}
              </p>
            ) : selected && projectId ? (
              <WorkItemDetail
                projectId={projectId}
                provider={provider}
                id={selected}
                summary={summaries.get(selected)}
                onBack={() => setSelected(null)}
                onOpenItem={setSelected}
              />
            ) : items.isError ? (
              <p role="alert" className="text-failed p-4 text-sm">{items.error.message}</p>
            ) : items.isPending ? (
              <p role="status" className="text-muted-fg p-4 text-sm">{t("workItems.searching")}</p>
            ) : list.length === 0 ? (
              <p className="text-muted-fg p-4 text-sm">{t("workItems.empty")}</p>
            ) : (
              <nav aria-label={t("workItems.list")} className="py-1">
                {orderColumns(groupWorkItems(list), columns).filter((group) => group.items.length > 0).map((group) => (
                  <section key={group.name} aria-label={group.name || t("workItems.noColumn")} className="py-1">
                    <h3 className="text-muted-fg flex items-center gap-2 px-3 py-1 text-xs font-medium tracking-wide uppercase">
                      <span className="truncate">{group.name || t("workItems.noColumn")}</span>
                      <span className="tabular-nums">{group.items.length}</span>
                    </h3>
                    <ul>
                      {group.items.map((item) => (
                        <WorkItemRow
                          key={item.id}
                          item={item}
                          summary={summaries.get(item.id)}
                          delegating={delegating === item.id}
                          onOpen={() => setSelected(item.id)}
                          onDelegate={() => void delegateFromList(item.id)}
                        />
                      ))}
                    </ul>
                  </section>
                ))}
              </nav>
            )}
          </div>
        </>
      )}
    </section>
  );
}

function WorkItemRow({ item, summary, delegating, onOpen, onDelegate }: {
  item: WorkItem;
  summary: SourceTasksSummary | undefined;
  delegating: boolean;
  onOpen: () => void;
  onDelegate: () => void;
}) {
  const { t } = useTranslation();
  const meta = [...item.assignees, ...item.labels].join(" · ");
  return (
    <li className="group hover:bg-muted/60 flex min-w-0 items-start gap-1 px-2">
      <button
        type="button"
        onClick={onOpen}
        className="flex min-w-0 flex-1 cursor-pointer flex-col gap-0.5 rounded-md px-1 py-1.5 text-start"
      >
        <span className="flex w-full min-w-0 items-center gap-2 text-sm">
          <span className="text-muted-fg shrink-0 text-xs tabular-nums">{workItemNumber(item)}</span>
          <span className="min-w-0 flex-1 truncate font-medium">{item.title}</span>
          {summary && <SourceTasksBadge summary={summary} />}
        </span>
        {meta && <span className="text-muted-fg truncate text-xs">{meta}</span>}
      </button>
      <Button
        aria-label={t("workItems.delegateItem", { title: item.title })}
        title={t("workItems.delegate")}
        disabled={delegating}
        onClick={onDelegate}
        className={cx(ghost, "mt-1 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 focus-visible:opacity-100")}
      >
        <SendIcon aria-hidden className="size-3.5" />
      </Button>
    </li>
  );
}

function WorkItemDetail({ projectId, provider, id, summary, onBack, onOpenItem }: {
  projectId: string;
  provider: IntegrationProvider;
  id: string;
  summary: SourceTasksSummary | undefined;
  onBack: () => void;
  onOpenItem: (id: string) => void;
}) {
  const { t } = useTranslation();
  const item = useQuery(workItemQuery(projectId, provider, id));
  const data = item.data;
  const images = { projectId, provider, id };
  return (
    <article aria-label={data ? `${workItemNumber(data)} ${data.title}` : undefined} className="flex flex-col gap-4 p-3">
      <div className="flex items-center gap-1">
        <Button onClick={onBack} className={cx(ghost, "gap-1 text-xs")}>
          <ArrowLeftIcon aria-hidden className="size-3.5" /> {t("workItems.back")}
        </Button>
      </div>
      {item.isError ? (
        <p role="alert" className="text-failed text-sm">{item.error.message}</p>
      ) : !data ? (
        <p role="status" className="av-shimmer text-muted-fg text-sm">{t("workItems.loading")}</p>
      ) : (
        <>
          <header className="flex flex-col gap-2">
            <span className="text-muted-fg flex flex-wrap items-center gap-x-2 gap-y-1 text-xs">
              <ProviderIcon provider={data.provider} className="size-3.5" />
              <span className="tabular-nums">{workItemNumber(data)}</span>
              {(data.column ?? data.state) && <span>{[data.column, data.state].filter(Boolean).join(" · ")}</span>}
              {data.assignees.length > 0 && <span>{data.assignees.join(", ")}</span>}
            </span>
            <h3 className="text-base font-semibold">{data.title}</h3>
            {data.labels.length > 0 && (
              <ul aria-label={t("workItems.labels")} className="flex flex-wrap gap-1">
                {data.labels.map((label) => (
                  <li key={label} className="bg-muted rounded-pill px-2 py-px text-xs">{label}</li>
                ))}
              </ul>
            )}
            <div className="flex flex-wrap gap-2">
              <Button className="bg-primary text-primary-fg border-primary h-auto px-2.5 py-1 text-sm" onClick={() => delegateWorkItem(projectId, data)}>
                <SendIcon aria-hidden className="size-3.5" /> {t("workItems.delegate")}
              </Button>
              {data.url && (
                <Button className="h-auto px-2.5 py-1 text-sm" onClick={() => open(data.url, t("workItems.openError"))}>
                  <ExternalLinkIcon aria-hidden className="size-3.5" /> {t("workItems.openInBrowser")}
                </Button>
              )}
              <StateMenu projectId={projectId} provider={provider} item={data} />
            </div>
          </header>

          {data.parent && (
            <Section title={t("workItems.parent")}>
              <RelativeButton provider={provider} relative={data.parent} onOpen={onOpenItem} />
            </Section>
          )}

          {data.body?.trim() ? (
            <WorkItemMarkdown text={data.body} source={images} />
          ) : (
            <p className="text-muted-fg text-sm">{t("workItems.noDescription")}</p>
          )}

          {data.children.length > 0 && (
            <Section title={t("workItems.children")} count={data.children.length}>
              <ul className="flex flex-col">
                {data.children.map((child) => (
                  <li key={child.id}><RelativeButton provider={provider} relative={child} onOpen={onOpenItem} /></li>
                ))}
              </ul>
            </Section>
          )}

          <Section title={t("workItems.linkedTasks")} count={summary?.count}>
            {summary ? (
              <ul className="flex flex-col gap-1">
                {summary.tasks.map((task) => (
                  <li key={task.id} className="flex min-w-0 items-center gap-2 text-sm">
                    <StatusBadge status={task.status} className="shrink-0" />
                    <Link
                      to="/tasks/$taskId"
                      params={{ taskId: task.id }}
                      search={(s) => s}
                      className="min-w-0 flex-1 truncate hover:underline"
                    >
                      {task.role ?? task.prompt.split("\n")[0]}
                    </Link>
                    <time dateTime={task.created_at} className="text-muted-fg shrink-0 text-xs">{dateTime(task.created_at)}</time>
                  </li>
                ))}
              </ul>
            ) : (
              <p className="text-muted-fg text-sm">{t("workItems.noTasks")}</p>
            )}
          </Section>

          {data.attachments.length > 0 && (
            <Section title={t("workItems.attachments")} count={data.attachments.length}>
              <ul className="flex flex-col">
                {data.attachments.map((file) => (
                  <li key={file.url}>
                    <button
                      type="button"
                      title={t("workItems.openInBrowser")}
                      onClick={() => open(file.url, t("workItems.openError"))}
                      className="hover:bg-muted/60 flex w-full min-w-0 cursor-pointer items-center gap-2 rounded-md px-1 py-1 text-start text-sm"
                    >
                      <PaperclipIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
                      <span className="min-w-0 flex-1 truncate">{file.name}</span>
                      {file.size !== null && <span className="text-muted-fg shrink-0 text-xs tabular-nums">{bytes(file.size)}</span>}
                    </button>
                  </li>
                ))}
              </ul>
            </Section>
          )}

          {data.comments.length > 0 && (
            <Section title={t("workItems.comments")} count={data.comments.length}>
              <ol className="flex flex-col gap-3">
                {data.comments.map((comment, i) => (
                  <li key={`${comment.created_at}-${i}`} className="border-line flex flex-col gap-1 border-s-2 ps-2">
                    <span className="text-muted-fg text-xs">
                      {[comment.author, comment.created_at && dateTime(comment.created_at)].filter(Boolean).join(" · ")}
                    </span>
                    <WorkItemMarkdown text={comment.body} source={images} />
                  </li>
                ))}
              </ol>
            </Section>
          )}
        </>
      )}
    </article>
  );
}

/**
 * Muda o estado do item na origem: os estados vêm do daemon quando o menu abre (o atual marcado e
 * desabilitado); ir para um estado que fecha o item pede confirmação. O erro do daemon vira um aviso.
 */
function StateMenu({ projectId, provider, item }: { projectId: string; provider: IntegrationProvider; item: WorkItem }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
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
  return (
    <>
      <Menu open={open} onOpenChange={setOpen}>
        <MenuTrigger
          disabled={change.isPending}
          aria-label={t("workItems.state.change", { state: item.state ?? "" })}
          className="h-auto px-2.5 py-1 text-sm"
        >
          {/* Num `span`: o `web.css` trata `aria-label` com um único elemento filho como botão só de ícone. */}
          <span>{change.isPending ? t("workItems.state.changing") : t("workItems.state.button")}</span>
          <ChevronDownIcon aria-hidden className="size-3.5" />
        </MenuTrigger>
        <MenuContent>
          {states.isError ? (
            <p role="alert" className="text-failed max-w-64 px-2 py-1.5 text-sm">{states.error.message}</p>
          ) : states.isPending ? (
            <p role="status" className="av-shimmer text-muted-fg px-2 py-1.5 text-sm">{t("workItems.state.loading")}</p>
          ) : list.length === 0 ? (
            <p className="text-muted-fg px-2 py-1.5 text-sm">{t("workItems.state.none")}</p>
          ) : (
            list.map((state) => (
              <MenuItem key={state.id} disabled={state.current} onSelect={() => choose(state)}>
                <CheckIcon aria-hidden className={cx("size-3.5", !state.current && "invisible")} />
                {state.label}
                {state.current && <span className="sr-only"> ({t("workItems.state.current")})</span>}
              </MenuItem>
            ))
          )}
        </MenuContent>
      </Menu>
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
            <AlertDialogClose value="confirm" onClick={() => confirming && apply(confirming)}>
              {t("workItems.state.confirm", { state: confirming?.label ?? "" })}
            </AlertDialogClose>
          </div>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}

function Section({ title, count, children }: { title: string; count?: number; children: ReactNode }) {
  return (
    <section aria-label={title} className="flex flex-col gap-1.5">
      <h4 className="text-muted-fg flex items-center gap-2 text-xs font-medium tracking-wide uppercase">
        {title}
        {count !== undefined && <span className="tabular-nums">{count}</span>}
      </h4>
      {children}
    </section>
  );
}

function RelativeButton({ provider, relative, onOpen }: {
  provider: IntegrationProvider;
  relative: WorkItemRelative;
  onOpen: (id: string) => void;
}) {
  return (
    <button
      type="button"
      onClick={() => onOpen(relative.id)}
      className="hover:bg-muted/60 flex w-full min-w-0 cursor-pointer items-center gap-2 rounded-md px-1 py-1 text-start text-sm"
    >
      <span className="text-muted-fg shrink-0 text-xs tabular-nums">
        {itemNumber(provider, relative.id, relative.kind)}
      </span>
      <span className="min-w-0 flex-1 truncate">{relative.title}</span>
      {relative.state && <span className="text-muted-fg shrink-0 text-xs">{relative.state}</span>}
    </button>
  );
}
