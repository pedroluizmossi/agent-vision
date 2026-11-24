import { useState } from "react";
import { useNavigate, useParams, useSearch } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Listbox, ListboxItem } from "@ui-sdk/react/listbox";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { ChevronRightIcon, FolderIcon, RotateCwIcon } from "lucide-react";
import { AGENT_LABEL, isTerminal, type Task } from "@/api";
import { useNow } from "@/hooks/use-now";
import { useTasks } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { basename, duration, relative } from "@/lib/format";
import { hasDesktopSessionApi, useLocalSessions, type LocalSession } from "@/lib/sessions";
import { FILTERS, type Filter } from "@/router-search";
import { AgentChip, STATUS_BG, StatusBadge } from "./StatusBadge";

export function applyFilter(tasks: Task[], filter: Filter): Task[] {
  if (filter === "active") return tasks.filter((t) => !isTerminal(t.status));
  if (filter === "failed") return tasks.filter((t) => t.status === "failed");
  return tasks;
}

const LABEL: Record<Filter, string> = { active: "Ativas", all: "Todas", failed: "Falhas" };

type Project = { cwd: string | null; tasks: Task[]; sessions: LocalSession[] };

function projectGroups(tasks: Task[], sessions: LocalSession[]) {
  const groups = new Map<string | null, Project>();
  function group(dir: string | null) {
    const cwd = (dir && (dir.replace(/\/+$/, "") || "/")) || null;
    let current = groups.get(cwd);
    if (!current) {
      current = { cwd, tasks: [], sessions: [] };
      groups.set(cwd, current);
    }
    return current;
  }
  for (const task of tasks) group(task.cwd).tasks.push(task);
  for (const session of sessions) group(session.cwd).sessions.push(session);
  return [...groups.values()].sort((a, b) =>
    a.cwd === null ? 1 : b.cwd === null ? -1 : a.cwd.localeCompare(b.cwd, "pt-BR"),
  );
}

const SESSION_FILTERS = [
  { value: "all", label: "Todas" },
  { value: "claude_code", label: AGENT_LABEL.claude_code },
  { value: "codex", label: AGENT_LABEL.codex },
] as const;

export function ProjectSidebar() {
  const { data: tasks = [] } = useTasks();
  const filter = useSearch({ from: "__root__" }).filter ?? "all";
  const params = useParams({ strict: false });
  const navigate = useNavigate();
  const sessions = useLocalSessions();
  const desktop = hasDesktopSessionApi();
  const [agent, setAgent] = useState("all");
  const local = (sessions.data?.sessions ?? []).filter((s) => agent === "all" || s.agent === agent);
  const projects = projectGroups(applyFilter(tasks, filter), local);
  const selected = projects.find((project) =>
    project.tasks.some((task) => task.id === params.taskId) ||
    project.sessions.some((session) => session.id === params.sessionId && session.agent === params.agent),
  );

  return (
    <aside aria-label="Projetos" className="flex min-h-0 min-w-0 flex-col border-b border-line min-[720px]:border-r min-[720px]:border-b-0">
      <div className="space-y-2 border-b border-line p-3">
        <div className="flex items-center justify-between gap-2">
          <h2 className="text-sm font-semibold">Projetos</h2>
          {desktop && (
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
                {applyFilter(tasks, f).length}
              </span>
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
        {desktop && (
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
        {desktop && sessions.isPending && <p role="status" className="text-muted-fg p-2 text-xs">Carregando sessões…</p>}
        {sessions.isError && <p role="alert" className="text-failed p-2 text-xs">Não foi possível listar as sessões.</p>}
        {!!sessions.data?.unreadable && (
          <p role="status" className="text-muted-fg p-2 text-xs">Histórico parcialmente legível ({sessions.data.unreadable}).</p>
        )}
        {projects.length === 0 && (!desktop || !sessions.isPending) && (
          <p className="text-muted-fg p-4 text-center text-sm">Nenhum projeto com esses filtros.</p>
        )}
        {projects.map((project) => (
          <ProjectGroup key={project.cwd ?? ""} project={project} initiallyOpen={project === (selected ?? projects[0])} />
        ))}
        {!desktop && <p className="text-muted-fg p-2 text-xs">Sessões locais disponíveis no app desktop.</p>}
      </div>
    </aside>
  );
}

function ProjectGroup({ project, initiallyOpen }: { project: Project; initiallyOpen: boolean }) {
  const { cwd, tasks, sessions } = project;
  const label = cwd ?? "Sem projeto";
  const [open, setOpen] = useState<boolean>();

  return (
    <Collapsible open={open ?? initiallyOpen} onOpenChange={setOpen} className="border-line rounded-lg border">
      <CollapsibleTrigger aria-label={`Projeto ${label}`} title={cwd ?? undefined} className="group w-full gap-2 px-2 py-2 text-left">
        <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
        <FolderIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-sm font-medium">{cwd ? basename(cwd) : label}</span>
          {cwd && <span className="text-muted-fg block truncate text-xs">{cwd}</span>}
        </span>
        <span className="text-muted-fg shrink-0 text-xs tabular-nums" aria-hidden>{tasks.length + sessions.length}</span>
      </CollapsibleTrigger>
      <CollapsiblePanel className="space-y-2 px-2 pb-2">
        <ProjectItems project={project} />
      </CollapsiblePanel>
    </Collapsible>
  );
}

function ProjectItems({ project }: { project: Project }) {
  const { cwd, tasks, sessions } = project;
  const label = cwd ?? "Sem projeto";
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
  );
}
