// O cabeçalho de cada projeto ou pasta, com a atividade, o git e as listas de dentro.

import { useProjectWorkspace } from "@/lib/task-workspace";
import { memo, useEffect, type ReactNode } from "react";
import { Link, useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { ChevronRightIcon, EllipsisIcon, FoldersIcon } from "lucide-react";
import { LocalGitSummary } from "@/components/LocalGitSummary";
import { SidebarBacklogTree, useSidebarBacklog } from "@/components/SidebarBacklog";
import type { ActiveSession, Project } from "@/api";
import { useProjectGit } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { setGroupOpen, useSidebarState } from "@/lib/sidebar-state";
import { ActionMenu } from "@/components/menus/ActionMenu";
import type { ActivityIndicator } from "@/lib/user-settings";
import { basename, count } from "@/lib/format";
import type { FolderNode } from "@/lib/project-tree";
import { useUserSettings } from "@/lib/settings-context";
import { ProjectIcon } from "@/components/ProjectIcon";
import type { Group } from "./groups";
import { Section } from "./sidebar-parts";
import { ChatItems } from "./ChatItems";
import { TaskItems } from "./TaskItems";
import { SessionItems } from "./SessionItems";

/** Uma pasta do disco com projetos dentro (`lib/project-tree.ts`). Recolhida, soma a atividade de todos. */
export function FolderGroup({ folder, groups, indicator, initiallyOpen, selection, children }: {
  folder: FolderNode<Group>;
  groups: Group[];
  indicator: ActivityIndicator;
  initiallyOpen: boolean;
  /** Projeto selecionado aqui dentro; ao mudar, a pasta se expande para mostrá-lo. */
  selection?: string;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  const key = `dir:${folder.path}`;
  const open = useSidebarState((s) => s.open[key]) ?? initiallyOpen;
  useEffect(() => {
    if (selection) setGroupOpen(key, true);
  }, [selection, key]);
  const total = {
    activeTasks: groups.reduce((sum, g) => sum + g.activeTasks, 0),
    activeSessions: groups.reduce((sum, g) => sum + g.activeSessions, 0),
  };
  return (
    <Collapsible open={open} onOpenChange={(next) => setGroupOpen(key, next)} className="border-line border-b py-0.5 last:border-0">
      <CollapsibleTrigger aria-label={t("sidebar.folder", { name: folder.name })} title={folder.path}
        className="group hover:bg-muted/60 flex w-full min-w-0 items-center gap-1.5 rounded-md px-1.5 py-1 text-left">
        <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
        <FoldersIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
        <span className="text-muted-fg min-w-0 flex-1 truncate text-xs font-semibold">{folder.name}</span>
        {!open && <Activity group={total} indicator={indicator} />}
        <span title={t("sidebar.folderProjects", { count: groups.length })} className="text-muted-fg shrink-0 text-xs tabular-nums">
          {count(groups.length)}
        </span>
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <div className="border-line ms-2.5 border-s ps-1">{children}</div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

export const ProjectGroup = memo(function ProjectGroup({
  group,
  filtered,
  indicator,
  live,
  initiallyOpen,
  selection,
}: {
  group: Group;
  filtered: boolean;
  indicator: ActivityIndicator;
  /** Sessões ativas por `agent:id`. */
  live: ReadonlyMap<string, ActiveSession>;
  initiallyOpen: boolean;
  /** Item selecionado dentro deste projeto; ao mudar, o projeto se expande para mostrá-lo. */
  selection?: string;
}) {
  const { t } = useTranslation();
  const { sidebarGit } = useUserSettings();
  const { project, cwd } = group;
  const name = project?.name ?? basename(cwd);
  const saved = useSidebarState((s) => s.open[group.key]);
  const open = saved ?? initiallyOpen;
  const setOpen = (next: boolean) => setGroupOpen(group.key, next);
  useEffect(() => {
    if (selection) setGroupOpen(group.key, true);
  }, [selection, group.key]);
  return (
    <Collapsible open={open} onOpenChange={setOpen} className="border-line border-b py-1 last:border-0">
      <ActionMenu extra={project && <ProjectShortcuts project={project} />} className="group/header hover:bg-muted/60 flex items-center gap-1 rounded-md pr-1"
        target={{ kind: "project", project, cwd }}>
        <CollapsibleTrigger aria-label={t("sidebar.project", { name })} title={cwd} className="group min-w-0 flex-1 gap-1.5 px-1.5 py-1.5 text-left">
          <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
          <ProjectIcon name={name} dim={!project} className="size-4" />
          <span className="min-w-0 flex-1">
            <span className="block truncate text-sm font-medium">{name}</span>
            {project ? sidebarGit && <GitSummary project={project} live={open} /> : (
              <span className="text-muted-fg block truncate text-xs">{t("sidebar.outsideProjects", { path: cwd })}</span>
            )}
          </span>
          <Activity group={group} indicator={indicator} />
        </CollapsibleTrigger>
        <MenuTrigger
          aria-label={t("sidebar.projectOptions", { name })}
          title={t("sidebar.projectOptionsHint")}
          className="text-muted-fg size-6 shrink-0 border-transparent bg-transparent p-0 opacity-0 shadow-none group-hover/header:opacity-100 focus-visible:opacity-100 data-open:opacity-100"
        >
          <EllipsisIcon aria-hidden className="size-3.5" />
        </MenuTrigger>
      </ActionMenu>
      {/* O padding fica dentro: na caixa animada, ele seria o piso da altura e o cartão daria um pulo no fim. */}
      <CollapsiblePanel>
        <div className="space-y-1 ps-2 pb-1">
          <GroupItems group={group} live={live} filtered={filtered} label={project ? name : cwd} />
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
});

export function GitSummary({ project, live = true }: { project: Project; live?: boolean }) {
  const git = useProjectGit(project.id, live).data;
  return <LocalGitSummary project={project} git={git} />;
}

function Activity({ group, indicator }: { group: Pick<Group, "activeTasks" | "activeSessions">; indicator: ActivityIndicator }) {
  const { t } = useTranslation();
  const { activeTasks, activeSessions } = group;
  if (activeTasks === 0 && activeSessions === 0) return null;
  const items = [
    activeTasks > 0 && { key: "tasks", count: activeTasks, label: t("sidebar.activeTasks", { count: activeTasks }), dot: "bg-running", badge: "bg-running/15 text-running" },
    activeSessions > 0 && { key: "sessions", count: activeSessions, label: t("sidebar.activeSessions", { count: activeSessions }), dot: "bg-primary", badge: "bg-primary/15 text-primary" },
  ].filter((item) => !!item);
  const label = items.map((item) => item.label).join(" · ");

  return (
    <span data-activity={indicator} title={label} className="flex shrink-0 items-center gap-1">
      <span className="sr-only">{label}</span>
      {items.map((item) =>
        indicator === "dot" ? (
          <span
            key={item.key}
            aria-hidden
            className={cx("size-2 rounded-pill", item.dot, item.key === "tasks" && "animate-pulse motion-reduce:animate-none")}
          />
        ) : (
          <span key={item.key} aria-hidden className={cx("min-w-5 rounded-pill px-1.5 text-center text-xs font-medium tabular-nums", item.badge)}>
            {count(item.count)}
          </span>
        ),
      )}
    </span>
  );
}

const GroupItems = memo(function GroupItems({ group, live, filtered, label }: { group: Group; live: ReadonlyMap<string, ActiveSession>; filtered: boolean; label: string }) {
  const { project } = group;
  return (
    <>
      {project && <ChatItems project={project} label={label} stateKey={`${group.key}:chats`} />}
      <TaskItems project={project} tasks={group.tasks} filtered={filtered} label={label} stateKey={`${group.key}:tasks`} />
      {project && <BacklogItems project={project} label={label} stateKey={`${group.key}:backlog`} />}
      {project && <SessionItems sessions={group.sessions} live={live} label={label} stateKey={`${group.key}:sessions`} />}
    </>
  );
});

/** Épicos, features e tarefas planejadas do projeto; some sem planejamento ou com a opção desligada. */
function BacklogItems({ project, label, stateKey }: { project: Project; label: string; stateKey: string }) {
  const { t } = useTranslation();
  const enabled = useUserSettings().sidebarBacklog;
  const { nodes, open } = useSidebarBacklog(project.id);
  if (!enabled || nodes.length === 0) return null;
  return (
    <Section title={t("sidebar.backlogCount", { count: open })} stateKey={stateKey} reveal={false}>
      <SidebarBacklogTree projectId={project.id} nodes={nodes} label={label} />
      <Link
        to="/board/$projectId"
        params={{ projectId: project.id }}
        search={(s) => ({ ...s, view: "plan", item: undefined })}
        className="text-primary block px-1 text-xs underline-offset-2 hover:underline"
      >
        {t("sidebar.openBacklog")}
      </Link>
    </Section>
  );
}

/** Atalhos de navegação do projeto que não são ações do catálogo: o planejamento e os arquivos abertos. */
function ProjectShortcuts({ project }: { project: Project }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const params = { projectId: project.id };
  const { update } = useProjectWorkspace(project.id);
  return <>
    <MenuItem onSelect={() => void navigate({ to: "/board/$projectId", params, search: { view: "plan" } })}>{t("plannedWork.title")}</MenuItem>
    <MenuItem onSelect={() => {
      update((state) => ({ ...state, filesOpen: true }));
      void navigate({ to: "/projects/$projectId", params });
    }}>{t("taskFiles.title")}</MenuItem>
  </>;
}
