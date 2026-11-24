import { useState } from "react";
import { useNavigate, useParams, useSearch } from "@tanstack/react-router";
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

const LABEL: Record<Filter, string> = { active: "Ativas", all: "Todas", failed: "Falhas" };

type Group = { key: string; project?: Project; cwd: string; tasks: Task[]; sessions: LocalSession[] };

function groups(projects: Project[], tasks: Task[], sessions: LocalSession[]): Group[] {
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
    (a.project?.name ?? basename(a.cwd)).localeCompare(b.project?.name ?? basename(b.cwd), "pt-BR");
  return [...[...registered.values()].sort(byName), ...[...outside.values()].sort(byName)];
}

const SESSION_FILTERS = [
  { value: "all", label: "Todas" },
  { value: "claude_code", label: AGENT_LABEL.claude_code },
  { value: "codex", label: AGENT_LABEL.codex },
] as const;

export function ProjectSidebar({ disabled }: { disabled?: boolean }) {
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
  const list = groups(projects.data ?? [], applyFilter(tasks.data ?? [], filter), local);
  const selected = list.find((group) =>
    group.tasks.some((task) => task.id === params.taskId) ||
    group.sessions.some((session) => session.id === params.sessionId && session.agent === params.agent),
  );
  const noProjects = projects.isSuccess && projects.data.length === 0;

  return (
    <aside aria-label="Projetos" className="flex min-h-0 min-w-0 flex-col border-b border-line min-[720px]:border-r min-[720px]:border-b-0">
      <div className="space-y-2 border-b border-line p-3">
        <div className="flex items-center justify-between gap-2">
          <h2 className="text-sm font-semibold">Projetos</h2>
          <div className="flex items-center gap-1">
            {desktop && !noProjects && (
              <Button
                aria-label="Atualizar sessões"
                title="Atualizar sessões"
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
        <p className="text-muted-fg text-xs">Tarefas</p>
        <SegmentedControl
          aria-label="Filtrar tarefas"
          value={filter}
          onValueChange={(value) =>
            value && navigate({ to: ".", search: (s) => ({ ...s, filter: value as Filter }) })
          }
          className="w-full"
        >
          <SegmentedControlIndicator />
          {FILTERS.map((f) => (
            <SegmentedControlItem key={f} value={f} className="flex-1 gap-1.5">
              {LABEL[f]}
              <span aria-hidden className="text-muted-fg tabular-nums">
                {filterCount(counts.data, f) ?? applyFilter(tasks.data ?? [], f).length}
              </span>
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
        {desktop && !noProjects && (
          <>
            <p className="text-muted-fg text-xs">Sessões</p>
            <SegmentedControl
              aria-label="Filtrar sessões"
              value={agent}
              onValueChange={(value) => value && setAgent(value)}
              className="w-full"
            >
              <SegmentedControlIndicator />
              {SESSION_FILTERS.map(({ value, label }) => (
                <SegmentedControlItem key={value} value={value} className="flex-1 px-1">{label}</SegmentedControlItem>
              ))}
            </SegmentedControl>
          </>
        )}
      </div>

      <div className="relative min-h-0 flex-1 space-y-2 overflow-y-auto overscroll-y-contain p-2">
        {noProjects && (
          <div className="text-muted-fg flex flex-col items-center gap-2 p-4 text-center text-sm">
            <FolderPlusIcon aria-hidden className="size-6" />
            <p>Adicione um projeto para delegar tarefas e ver as sessões locais dele.</p>
          </div>
        )}
        {sessions.isLoading && <p role="status" className="text-muted-fg p-2 text-xs">Carregando sessões…</p>}
        {sessions.isError && <p role="alert" className="text-failed p-2 text-xs">Não foi possível listar as sessões.</p>}
        {!!sessions.data?.unreadable && (
          <p role="status" className="text-muted-fg p-2 text-xs">Histórico parcialmente legível ({sessions.data.unreadable}).</p>
        )}
        {list.length === 0 && !noProjects && !sessions.isLoading && (
          <p className="text-muted-fg p-4 text-center text-sm">Nenhum projeto com esses filtros.</p>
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
            {tasks.isFetchingNextPage ? "Carregando…" : "Carregar tarefas mais antigas"}
          </Button>
        )}
        {!desktop && !noProjects && <p className="text-muted-fg p-2 text-xs">Sessões locais disponíveis no app desktop.</p>}
      </div>
    </aside>
  );
}

function ProjectGroup({ group, initiallyOpen }: { group: Group; initiallyOpen: boolean }) {
  const { project, cwd, tasks, sessions } = group;
  const name = project?.name ?? basename(cwd);
  const [open, setOpen] = useState<boolean>();

  return (
    <Collapsible open={open ?? initiallyOpen} onOpenChange={setOpen} className="border-line rounded-lg border">
      <div className="flex items-center gap-1 pr-1">
        <CollapsibleTrigger aria-label={`Projeto ${name}`} title={cwd} className="group min-w-0 flex-1 gap-2 px-2 py-2 text-left">
          <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
          <FolderIcon aria-hidden className={cx("size-4 shrink-0", project ? "text-muted-fg" : "text-muted-fg/50")} />
          <span className="min-w-0 flex-1">
            <span className="block truncate text-sm font-medium">{name}</span>
            <span className="text-muted-fg block truncate text-xs">{project ? cwd : `Fora dos projetos · ${cwd}`}</span>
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
  const addProject = useAddProject();
  return (
    <Button
      aria-label={`Adicionar ${cwd} como projeto`}
      title="Adicionar como projeto"
      disabled={addProject.isPending}
      onClick={() =>
        addProject.mutateAsync(cwd).catch((e: Error) =>
          toast.error("Não foi possível adicionar o projeto", { description: e.message }),
        )
      }
      className="size-7 shrink-0 p-0"
    >
      <FolderPlusIcon aria-hidden className="size-3.5" />
    </Button>
  );
}

function RemoveProjectButton({ project }: { project: Project }) {
  const removeProject = useRemoveProject();
  return (
    <AlertDialog onOpenChange={(open, details) => {
      if (!open && details.returnValue === "confirm") {
        removeProject.mutateAsync(project.id).catch((e: Error) =>
          toast.error("Não foi possível remover o projeto", { description: e.message }),
        );
      }
    }}>
      <AlertDialogTrigger aria-label={`Remover projeto ${project.name}`} title="Remover projeto" className="size-7 shrink-0 p-0">
        <FolderXIcon aria-hidden className="size-3.5" />
      </AlertDialogTrigger>
      <AlertDialogBackdrop />
      <AlertDialogContent className="flex w-[min(28rem,calc(100vw-2rem))] flex-col gap-4">
        <AlertDialogTitle className="text-lg font-semibold">Remover {project.name}?</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">
          O app deixa de ler as sessões locais de <code className="font-mono">{project.path}</code>. As
          tarefas e os arquivos do diretório não são apagados.
        </AlertDialogDescription>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>Cancelar</AlertDialogClose>
          <AlertDialogClose value="confirm" className="text-failed">Remover projeto</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function GroupItems({ group, label }: { group: Group; label: string }) {
  const { project, tasks, sessions } = group;
  const params = useParams({ strict: false });
  const navigate = useNavigate();
  const now = useNow();

  return (
    <>
        <h3 className="text-muted-fg px-1 pt-1 text-xs font-medium">Tarefas · {tasks.length}</h3>
        {tasks.length === 0 ? <p className="text-muted-fg px-1 text-xs">Nenhuma tarefa.</p> : (
          <Listbox
            aria-label={`Tarefas — ${label}`}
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
                    {t.role || "Sem função"}
                  </span>{" "}
                  <StatusBadge status={t.status} />
                </span>{" "}
                <span className="text-muted-fg line-clamp-2 text-sm leading-snug">{t.prompt}</span>{" "}
                <span className="text-muted-fg flex items-center gap-2 text-xs">
                  <AgentChip agent={t.agent} />{" "}
                  {t.turns > 1 && <span className="tabular-nums">{t.turns} turnos</span>}{" "}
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
            <h3 className="text-muted-fg px-1 pt-1 text-xs font-medium">Sessões · {sessions.length}</h3>
            {sessions.length === 0 ? <p className="text-muted-fg px-1 text-xs">Nenhuma sessão.</p> : (
              <Listbox
                aria-label={`Sessões — ${label}`}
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
                  const title = session.title || "Sessão sem título";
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
                        {session.archived && <span>Arquivada</span>}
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
