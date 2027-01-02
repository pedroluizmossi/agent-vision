import { useScope } from "@/lib/workspaces";
// O que as CLIs estão fazendo, em lista por estado. O estado é do daemon: aqui só se pede a ação.
import { useEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { CheckIcon, ListChecksIcon, Rows3Icon, TagIcon } from "lucide-react";
import { AGENT_LABEL, api, type AgentKind } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { GROUPINGS, PERIODS, type BoardFilter, type Column, type Grouping } from "@/lib/board";
import { BOARD_PAGE, useLabels, useProjects } from "@/lib/daemon";
import { plannedWorkOverviewKey, useWorkIndex } from "@/lib/planned-work";
import { useUserSettings } from "@/lib/settings-context";
import type { BoardScreenProps } from "../board-screen";
import { BulkBar } from "./BulkBar";
import { OriginSelect } from "@/components/OriginSelect";
import { FilterSelect } from "./FilterSelect";
import { LabelLanes } from "./LabelLanes";
import type { ListView } from "./list-view";
import { readPrefs, type ExecutionPrefs } from "./prefs";
import { ProjectLane } from "./ProjectLane";
import { StateGroups } from "./StateGroups";
import { useBoardKeys } from "./use-board-keys";
import { useSelection } from "./use-selection";

const ALL = "all";

export function ExecutionsView({ projectId, q, onItem }: BoardScreenProps) {
  const { t } = useTranslation();
  const settings = useUserSettings();
  const scope = useScope();
  const projects = (useProjects().data ?? []).filter(p => scope.includes(p.id) || p.id === projectId);
  const [stored, setStored] = usePersistentState<unknown>("av.board", null);
  const prefs = useMemo(() => readPrefs(stored), [stored]);
  const update = (patch: Partial<ExecutionPrefs>) => setStored({ ...prefs, ...patch });
  // Regrava só os campos válidos: o que outra versão guardou ali não fica para trás.
  useEffect(() => setStored((raw: unknown) => readPrefs(raw)), [setStored]);

  // Etiqueta escolhida no filtro ou clicada numa linha. Não fica salva: etiquetas vêm e vão.
  const [label, setLabel] = useState<string | undefined>();
  const known = (useLabels().data ?? []).map((l) => l.label);
  const labels = label && !known.includes(label) ? [label, ...known] : known;

  // Sem `boardSubtasks`, os grupos trazem só as tarefas principais e a mãe resume as subtarefas.
  const roots = settings.boardSubtasks ? undefined : true;
  const filter: BoardFilter = useMemo(
    () => ({ project: projectId ?? scope.param, agent: prefs.agent, origin: prefs.origin, q, label, period: prefs.period, roots, chats: settings.countChats }),
    [projectId, scope.param, prefs.agent, prefs.origin, prefs.period, q, label, roots, settings.countChats],
  );
  // Num projeto só não há o que separar por projeto.
  const groupBy: Grouping = projectId && prefs.groupBy === "project" ? "none" : prefs.groupBy;
  const groupings = GROUPINGS.filter((g) => !(projectId && g === "project"));

  const index = useWorkIndex(settings.workOnCards);
  // Só observa a consulta do `useWorkIndex`: antes de ela chegar, não dá para dizer "avulsa".
  const ready = useQuery({
    queryKey: plannedWorkOverviewKey,
    queryFn: ({ signal }) => api.plannedWorkOverview(signal),
    enabled: false,
  }).isSuccess;

  const selection = useSelection();
  // A linha em foco pelo teclado: só um id na memória.
  const [cursor, setCursor] = useState<string | null>(null);
  const area = useRef<HTMLDivElement>(null);
  useBoardKeys(area, { cursor, setCursor, selection });

  const toggle = <T,>(list: readonly T[], value: T) =>
    list.includes(value) ? list.filter((v) => v !== value) : [...list, value];
  const lane = (id: string) => ({
    open: !prefs.closedLanes.includes(id),
    onOpenChange: () => update({ closedLanes: toggle(prefs.closedLanes, id) }),
  });
  const view: ListView = {
    collapsed: prefs.collapsed,
    onToggleColumn: (column: Column) => update({ collapsed: toggle(prefs.collapsed, column) }),
    onLabel: setLabel,
    onItem,
    selection: selection.active ? selection : undefined,
    cursor,
    onCursor: setCursor,
    work: settings.workOnCards ? { index, ready } : null,
  };
  const agents = Object.entries(AGENT_LABEL).map(([value, text]) => ({ value: value as AgentKind, label: text }));

  return (
    <>
      <div className="flex shrink-0 flex-wrap items-center gap-2 px-4 py-2 md:px-8">
        <div role="group" aria-label={t("executions.filters")} className="flex flex-wrap items-center gap-2">
          <FilterSelect
            label={t("board.agent")}
            value={prefs.agent ?? ALL}
            options={[{ value: ALL, label: t("board.allAgents") }, ...agents]}
            onChange={(agent) => update({ agent: agent === ALL ? undefined : agent })}
          />
          <OriginSelect value={prefs.origin} onChange={(origin) => update({ origin })} />
          <FilterSelect
            label={t("board.period")}
            value={prefs.period}
            options={PERIODS.map((p) => ({ value: p, label: t(`board.period.${p}`) }))}
            onChange={(period) => update({ period })}
          />
          {labels.length > 0 && (
            <FilterSelect
              label={t("board.labelFilter")}
              icon={<TagIcon aria-hidden className="text-muted-fg size-3.5" />}
              value={label === undefined ? ALL : `label:${label}`}
              options={[{ value: ALL, label: t("board.allLabels") }, ...labels.map((l) => ({ value: `label:${l}`, label: l }))]}
              onChange={(value) => setLabel(value === ALL ? undefined : value.slice("label:".length))}
            />
          )}
          <FilterSelect
            label={t("board.groupBy")}
            icon={<Rows3Icon aria-hidden className="text-muted-fg size-3.5" />}
            value={groupBy}
            options={groupings.map((g) => ({ value: g, label: t(`board.grouping.${g}`) }))}
            onChange={(next) => update({ groupBy: next })}
          />
        </div>
        <Button onClick={selection.active ? selection.stop : selection.start} className="ms-auto">
          {selection.active ? <CheckIcon aria-hidden /> : <ListChecksIcon aria-hidden />}
          {t(selection.active ? "board.selectDone" : "board.select")}
        </Button>
      </div>
      <div ref={area} className="@container min-h-0 flex-1 overflow-y-auto px-4 pb-4 md:px-8">
        {groupBy === "project" ? (
          <div className="flex flex-col gap-3">
            {[...projects.map((p) => ({ id: p.id, name: p.name })), ...(scope.includes(undefined) ? [{ id: "none", name: t("board.noProject") }] : [])].map((project) => (
              <ProjectLane
                key={project.id}
                name={project.name}
                filter={{ ...filter, project: project.id }}
                {...lane(project.id)}
                view={view}
              />
            ))}
          </div>
        ) : groupBy === "label" ? (
          <LabelLanes filter={filter} showProject={!projectId} lane={lane} view={view} />
        ) : (
          <StateGroups filter={filter} pageSize={BOARD_PAGE} showProject={!projectId} view={view} />
        )}
      </div>
      {selection.active && selection.selected.size > 0 && <BulkBar selection={selection} />}
    </>
  );
}
