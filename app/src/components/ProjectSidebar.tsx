import { useState } from "react";
import { useNavigate, useParams, useSearch } from "@tanstack/react-router";
import { Trans, useTranslation } from "react-i18next";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Listbox, ListboxItem } from "@ui-sdk/react/listbox";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { toast } from "@ui-sdk/react/toast";
import { ChevronRightIcon, FolderIcon, FolderPlusIcon, FolderXIcon, RotateCwIcon } from "lucide-react";
import { AGENT_LABEL, isTerminal, type Project, type Task, type TaskCounts } from "@/api";
import { useNow } from "@/hooks/use-now";
import { useAddProject, useProjects, useRemoveProject, useTaskCounts, useTasks } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { basename, duration, relative } from "@/lib/format";
import { projectOf } from "@/lib/projects";
import { hasDesktopSessionApi, useProjectSessions, type LocalSession } from "@/lib/sessions";
import { FILTERS, type Filter } from "@/router-search";
import { AddProjectDialog } from "./AddProjectDialog";
import { AgentChip, STATUS_BG, StatusBadge } from "./StatusBadge";

export function applyFilter(tasks: Task[], filter: Filter): Task[] {
  if (filter === "active") return tasks.filter((t) => !isTerminal(t.status));
  if (filter === "failed") return tasks.filter((t) => t.status === "failed");
  return tasks;
}

export function filterCount(counts: TaskCounts | undefined, filter: Filter): number | undefined {
  if (!counts) return undefined;
  if (filter === "active") return counts.queued + counts.running;
  if (filter === "failed") return counts.failed;
  return Object.values(counts).reduce((sum, n) => sum + n, 0);
}

type Group = { key: string; project?: Project; cwd: string; tasks: Task[]; sessions: LocalSession[] };

function groups(projects: Project[], tasks: Task[], sessions: LocalSession[], locale: string | undefined): Group[] {
  const registered = new Map<string, Group>(
    projects.map((p) => [p.id, { key: p.id, project: p, cwd: p.path, tasks: [], sessions: [] }]),
  );
  const outside = new Map<string, Group>();
  for (const task of tasks) {
    const project = projectOf(task.cwd, projects);
    if (project) {
      registered.get(project.id)!.tasks.push(task);
      continue;
    }
    const cwd = task.cwd.replace(/\/+$/, "") || "/";
    let group = outside.get(cwd);
    if (!group) outside.set(cwd, (group = { key: `cwd:${cwd}`, cwd, tasks: [], sessions: [] }));
    group.tasks.push(task);
  }
  for (const session of sessions) {
    const project = projectOf(session.cwd, projects);
    if (project) registered.get(project.id)!.sessions.push(session);
  }
  const byName = (a: Group, b: Group) =>
    (a.project?.name ?? basename(a.cwd)).localeCompare(b.project?.name ?? basename(b.cwd), locale);
  return [...[...registered.values()].sort(byName), ...[...outside.values()].sort(byName)];
}

const SESSION_FILTERS = ["all", "claude_code", "codex", "omp"] as const;

export function ProjectSidebar({ disabled }: { disabled?: boolean }) {
  const { t, i18n } = useTranslation();
  const tasks = useTasks();
  const counts = useTaskCounts();
  const projects = useProjects();
  const filter = useSearch({ from: "__root__" }).filter ?? "all";
  const params = useParams({ strict: false });
  const navigate = useNavigate();
  const sessions = useProjectSessions();
  const desktop = hasDesktopSessionApi();
  const [agent, setAgent] = useState("all");
  const local = (sessions.data?.sessions ?? []).filter((s) => agent === "all" || s.agent === agent);
  const list = groups(projects.data ?? [], applyFilter(tasks.data ?? [], filter), local, i18n.resolvedLanguage);
  const selected = list.find((group) =>
    group.tasks.some((task) => task.id === params.taskId) ||
    group.sessions.some((session) => session.id === params.sessionId && session.agent === params.agent),
  );
  const noProjects = projects.isSuccess && projects.data.length === 0;

  return (
    <aside aria-label={t("sidebar.projects")} className="flex min-h-0 min-w-0 flex-col border-b border-line min-[720px]:border-r min-[720px]:border-b-0">
      <div className="space-y-2 border-b border-line p-3">
        <div className="flex items-center justify-between gap-2">
          <h2 className="text-sm font-semibold">{t("sidebar.projects")}</h2>
          <div className="flex items-center gap-1">
            {desktop && !noProjects && (
              <Button
                aria-label={t("sidebar.refreshSessions")}
                title={t("sidebar.refreshSessions")}
                onClick={() => sessions.refetch()}
                disabled={sessions.isFetching}
                className="size-7 p-0"
              >
                <RotateCwIcon aria-hidden className="size-3.5" />
              </Button>
            )}
            <AddProjectDialog disabled={disabled} />
          </div>
        </div>
        <p className="text-muted-fg text-xs">{t("sidebar.tasks")}</p>
        <SegmentedControl
          aria-label={t("sidebar.filterTasks")}
          value={filter}
          onValueChange={(value) =>
            value && navigate({ to: ".", search: (s) => ({ ...s, filter: value as Filter }) })
          }
          className="w-full"
        >
          <SegmentedControlIndicator />
          {FILTERS.map((f) => (
            <SegmentedControlItem key={f} value={f} className="flex-1 gap-1.5">
              {t(`sidebar.taskFilter.${f}`)}
              <span aria-hidden className="text-muted-fg tabular-nums">
                {filterCount(counts.data, f) ?? applyFilter(tasks.data ?? [], f).length}
              </span>
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
        {desktop && !noProjects && (
          <>
            <p className="text-muted-fg text-xs">{t("sidebar.sessions")}</p>
            <SegmentedControl
              aria-label={t("sidebar.filterSessions")}
              value={agent}
              onValueChange={(value) => value && setAgent(value)}
              className="w-full"
            >
              <SegmentedControlIndicator />
              {SESSION_FILTERS.map((value) => (
                <SegmentedControlItem key={value} value={value} className="flex-1 px-1">
                  {value === "all" ? t("sidebar.allSessions") : AGENT_LABEL[value]}
                </SegmentedControlItem>
              ))}
            </SegmentedControl>
          </>
        )}
      </div>

      <div className="relative min-h-0 flex-1 space-y-2 overflow-y-auto overscroll-y-contain p-2">
        {noProjects && (
          <div className="text-muted-fg flex flex-col items-center gap-2 p-4 text-center text-sm">
            <FolderPlusIcon aria-hidden className="size-6" />
            <p>{t("sidebar.noProjects")}</p>
          </div>
        )}
        {sessions.isLoading && <p role="status" className="text-muted-fg p-2 text-xs">{t("sidebar.loadingSessions")}</p>}
        {sessions.isError && <p role="alert" className="text-failed p-2 text-xs">{t("sidebar.sessionsError")}</p>}
        {!!sessions.data?.unreadable && (
          <p role="status" className="text-muted-fg p-2 text-xs">{t("sidebar.unreadableSessions", { count: sessions.data.unreadable })}</p>
        )}
        {list.length === 0 && !noProjects && !sessions.isLoading && (
          <p className="text-muted-fg p-4 text-center text-sm">{t("sidebar.noMatchingProjects")}</p>
        )}
        {list.map((group) => (
          <ProjectGroup key={group.key} group={group} initiallyOpen={group === (selected ?? list[0])} />
        ))}
        {tasks.hasNextPage && (
          <Button
            onClick={() => void tasks.fetchNextPage()}
            disabled={tasks.isFetchingNextPage}
            className="w-full text-xs"
          >
            {t(tasks.isFetchingNextPage ? "sidebar.loadingOlderTasks" : "sidebar.loadOlderTasks")}
          </Button>
        )}
        {!desktop && !noProjects && <p className="text-muted-fg p-2 text-xs">{t("sidebar.desktopSessions")}</p>}
      </div>
    </aside>
  );
}

function ProjectGroup({ group, initiallyOpen }: { group: Group; initiallyOpen: boolean }) {
  const { t } = useTranslation();
  const { project, cwd, tasks, sessions } = group;
  const name = project?.name ?? basename(cwd);
  const [open, setOpen] = useState<boolean>();

  return (
    <Collapsible open={open ?? initiallyOpen} onOpenChange={setOpen} className="border-line rounded-lg border">
      <div className="flex items-center gap-1 pr-1">
        <CollapsibleTrigger aria-label={t("sidebar.project", { name })} title={cwd} className="group min-w-0 flex-1 gap-2 px-2 py-2 text-left">
          <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
          <FolderIcon aria-hidden className={cx("size-4 shrink-0", project ? "text-muted-fg" : "text-muted-fg/50")} />
          <span className="min-w-0 flex-1">
            <span className="block truncate text-sm font-medium">{name}</span>
            <span className="text-muted-fg block truncate text-xs">{project ? cwd : t("sidebar.outsideProjects", { path: cwd })}</span>
          </span>
          <span className="text-muted-fg shrink-0 text-xs tabular-nums" aria-hidden>{tasks.length + sessions.length}</span>
        </CollapsibleTrigger>
        {project ? <RemoveProjectButton project={project} /> : <AddCwdButton cwd={cwd} />}
      </div>
      <CollapsiblePanel className="space-y-2 px-2 pb-2">
        <GroupItems group={group} label={project ? name : cwd} />
      </CollapsiblePanel>
    </Collapsible>
  );
}

function AddCwdButton({ cwd }: { cwd: string }) {
  const { t } = useTranslation();
  const addProject = useAddProject();
  return (
    <Button
      aria-label={t("sidebar.addDirectoryAsProject", { path: cwd })}
      title={t("sidebar.addAsProject")}
      disabled={addProject.isPending}
      onClick={() =>
        addProject.mutateAsync(cwd).catch((e: Error) =>
          toast.error(t("projects.addError"), { description: e.message }),
        )
      }
      className="size-7 shrink-0 p-0"
    >
      <FolderPlusIcon aria-hidden className="size-3.5" />
    </Button>
  );
}

function RemoveProjectButton({ project }: { project: Project }) {
  const { t } = useTranslation();
  const removeProject = useRemoveProject();
  return (
    <AlertDialog onOpenChange={(open, details) => {
      if (!open && details.returnValue === "confirm") {
        removeProject.mutateAsync(project.id).catch((e: Error) =>
          toast.error(t("sidebar.removeError"), { description: e.message }),
        );
      }
    }}>
      <AlertDialogTrigger aria-label={t("sidebar.removeNamedProject", { name: project.name })} title={t("sidebar.removeProject")} className="size-7 shrink-0 p-0">
        <FolderXIcon aria-hidden className="size-3.5" />
      </AlertDialogTrigger>
      <AlertDialogBackdrop />
      <AlertDialogContent className="flex w-[min(28rem,calc(100vw-2rem))] flex-col gap-4">
        <AlertDialogTitle className="text-lg font-semibold">{t("sidebar.removeConfirmTitle", { name: project.name })}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">
          <Trans t={t} i18nKey="sidebar.removeConfirmDescription" components={{ path: <code className="font-mono">{project.path}</code> }} />
        </AlertDialogDescription>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("projects.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" className="text-failed">{t("sidebar.removeProject")}</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function GroupItems({ group, label }: { group: Group; label: string }) {
  const { t: translate } = useTranslation();
  const { project, tasks, sessions } = group;
  const params = useParams({ strict: false });
  const navigate = useNavigate();
  const now = useNow();

  return (
    <>
        <h3 className="text-muted-fg px-1 pt-1 text-xs font-medium">{translate("sidebar.taskCount", { count: tasks.length })}</h3>
        {tasks.length === 0 ? <p className="text-muted-fg px-1 text-xs">{translate("sidebar.noTasks")}</p> : (
          <Listbox
            aria-label={translate("sidebar.projectTasks", { name: label })}
            className="task-list"
            value={params.taskId ?? null}
            onValueChange={(id) =>
              typeof id === "string" &&
              navigate({ to: "/tasks/$taskId", params: { taskId: id }, search: (s) => s })
            }
          >
            {tasks.map((t) => (
              <ListboxItem
                key={t.id}
                value={t.id}
                label={t.role || t.prompt}
                className={cx(
                  "group relative flex w-full flex-col gap-1.5 overflow-hidden rounded-lg border border-line py-2.5 pr-3 pl-4 text-left",
                  "data-highlighted:bg-muted data-selected:border-primary data-selected:ring-1 data-selected:ring-primary",
                )}
              >
                <span aria-hidden className={cx("absolute inset-y-0 left-0 w-1", STATUS_BG[t.status])} />
                <span className="flex items-center justify-between gap-2">
                  <span
                    className={cx(
                      "truncate text-sm font-medium",
                      t.role ? "capitalize" : "text-muted-fg",
                    )}
                  >
                    {t.role || translate("sidebar.noRole")}
                  </span>{" "}
                  <StatusBadge status={t.status} />
                </span>{" "}
                <span className="text-muted-fg line-clamp-2 text-sm leading-snug">{t.prompt}</span>{" "}
                <span className="text-muted-fg flex items-center gap-2 text-xs">
                  <AgentChip agent={t.agent} />{" "}
                  {t.turns > 1 && <span className="tabular-nums">{translate("sidebar.turnCount", { count: t.turns })}</span>}{" "}
                  <span className="ml-auto shrink-0 tabular-nums">
                    {isTerminal(t.status) ? relative(t.created_at, now) : duration(t, now)}
                  </span>
                </span>
              </ListboxItem>
            ))}
          </Listbox>
        )}
        {project && (
          <>
            <h3 className="text-muted-fg px-1 pt-1 text-xs font-medium">{translate("sidebar.sessionCount", { count: sessions.length })}</h3>
            {sessions.length === 0 ? <p className="text-muted-fg px-1 text-xs">{translate("sidebar.noSessions")}</p> : (
              <Listbox
                aria-label={translate("sidebar.projectSessions", { name: label })}
                className="task-list"
                value={params.agent && params.sessionId ? `${params.agent}:${params.sessionId}` : null}
                onValueChange={(value) => {
                  if (typeof value !== "string") return;
                  const session = sessions.find((s) => `${s.agent}:${s.id}` === value);
                  if (session) navigate({
                    to: "/sessions/$agent/$sessionId",
                    params: { agent: session.agent, sessionId: session.id },
                    search: (s) => s,
                  });
                }}
              >
                {sessions.map((session) => {
                  const title = session.title || translate("sidebar.untitledSession");
                  const date = new Date(session.updated_at_ms).toISOString();
                  return (
                    <ListboxItem
                      key={`${session.agent}:${session.id}`}
                      value={`${session.agent}:${session.id}`}
                      label={title}
                      className="border-line flex flex-col gap-1 rounded-lg border px-3 py-2 text-left data-highlighted:bg-muted data-selected:border-primary"
                    >
                      <span className="line-clamp-2 text-sm font-medium">{title}</span>
                      <span className="text-muted-fg flex flex-wrap items-center gap-x-2 gap-y-1 text-xs">
                        <AgentChip agent={session.agent} />
                        {session.archived && <span>{translate("sidebar.archivedSession")}</span>}
                        <time className="ml-auto shrink-0" dateTime={date}>{relative(date, now)}</time>
                      </span>
                    </ListboxItem>
                  );
                })}
              </Listbox>
            )}
          </>
        )}
    </>
  );
}
