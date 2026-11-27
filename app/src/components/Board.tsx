import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Input, InputClear, InputGroup } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { CheckIcon, ListChecksIcon, Rows3Icon, SearchIcon, TagIcon, XIcon } from "lucide-react";
import { AGENT_LABEL, isAgentKind, type AgentKind, type Task } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import {
  COLUMNS,
  GROUPINGS,
  PERIODS,
  moveCursor,
  type BoardFilter,
  type Column,
  type CursorMove,
  type Grouping,
  type Period,
} from "@/lib/board";
import { isTypingTarget } from "@/lib/commands";
import { useUserSettings } from "@/lib/settings-context";
import { BOARD_PAGE, useLabels, useProjects } from "@/lib/daemon";
import { pruneSelection, rangeIds } from "@/lib/bulk";
import { BoardColumns } from "./board/BoardColumns";
import { BulkBar } from "./board/BulkBar";
import { LabelLanes } from "./board/LabelLanes";
import { ProjectLane } from "./board/ProjectLane";
import type { Selection } from "./board/board-view";

const ALL = "all";

/** Preferências do quadro guardadas no navegador (`av.board`). */
interface BoardPrefs {
  agent?: AgentKind;
  period: Period;
  /** Faixas por projeto, por etiqueta ou nenhuma. */
  groupBy: Grouping;
  /** Colunas recolhidas. */
  collapsed: Column[];
  /** Faixas recolhidas: id do projeto, `none`, ou `label:<etiqueta>` e `nolabel` por etiqueta. */
  closedLanes: string[];
}

const DEFAULT_PREFS: BoardPrefs = { period: "week", groupBy: "none", collapsed: [], closedLanes: [] };

// O que vem do localStorage pode ser de outra versão ou ter sido editado à mão.
// Versões antigas guardavam `grouped: true` para as faixas por projeto.
function readPrefs(raw: (Partial<BoardPrefs> & { grouped?: unknown }) | null): BoardPrefs {
  const list = <T,>(value: unknown, ok: (v: unknown) => v is T): T[] =>
    Array.isArray(value) ? value.filter(ok) : [];
  return {
    agent: isAgentKind(raw?.agent) ? raw.agent : undefined,
    period: PERIODS.find((p) => p === raw?.period) ?? DEFAULT_PREFS.period,
    groupBy: GROUPINGS.find((g) => g === raw?.groupBy) ?? (raw?.grouped === true ? "project" : DEFAULT_PREFS.groupBy),
    collapsed: list(raw?.collapsed, (v): v is Column => COLUMNS.includes(v as Column)),
    closedLanes: list(raw?.closedLanes, (v): v is string => typeof v === "string"),
  };
}

function useDebounced<T>(value: T, ms: number): T {
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    const id = setTimeout(() => setDebounced(value), ms);
    return () => clearTimeout(id);
  }, [value, ms]);
  return debounced;
}

export function Board({ projectId }: { projectId?: string }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const projects = useProjects().data ?? [];
  const [stored, setStored] = usePersistentState<Partial<BoardPrefs> | null>("av.board", null);
  const prefs = readPrefs(stored);
  const update = (patch: Partial<BoardPrefs>) => setStored({ ...prefs, ...patch });
  const [search, setSearch] = useState("");
  const q = useDebounced(search.trim(), 250);
  // Etiqueta escolhida no filtro ou clicada num cartão. Não fica salva: etiquetas vêm e vão.
  const [label, setLabel] = useState<string | undefined>();
  const labels = useLabels().data ?? [];
  const labelOptions = label && !labels.some((l) => l.label === label) ? [label, ...labels.map((l) => l.label)] : labels.map((l) => l.label);
  const settings = useUserSettings();
  // Sem `boardSubtasks`, as colunas trazem só as tarefas principais e a mãe resume as subtarefas.
  const roots = settings.boardSubtasks ? undefined : true;
  const filter: BoardFilter = useMemo(
    () => ({ project: projectId, agent: prefs.agent, q: q || undefined, label, period: prefs.period, roots }),
    [projectId, prefs.agent, prefs.period, q, label, roots],
  );
  // No quadro de um projeto não há o que separar por projeto.
  const groupBy: Grouping = projectId && prefs.groupBy === "project" ? "none" : prefs.groupBy;
  const groupings = GROUPINGS.filter((g) => !(projectId && g === "project"));
  const selection = useSelection();
  const toggleColumn = (column: Column) =>
    update({
      collapsed: prefs.collapsed.includes(column)
        ? prefs.collapsed.filter((c) => c !== column)
        : [...prefs.collapsed, column],
    });
  const lane = (id: string) => ({
    open: !prefs.closedLanes.includes(id),
    onOpenChange: (open: boolean) =>
      update({ closedLanes: open ? prefs.closedLanes.filter((l) => l !== id) : [...prefs.closedLanes, id] }),
  });
  // O cartão em foco pelo teclado. Só um id na memória; as colunas continuam vindo do daemon.
  const [cursor, setCursor] = useState<string | null>(null);
  const area = useRef<HTMLDivElement>(null);
  useBoardKeys(area, { cursor, setCursor, selection, enabled: settings.keyboardShortcuts });
  const view = {
    collapsed: prefs.collapsed,
    onToggleColumn: toggleColumn,
    onLabel: setLabel,
    selection: selection.active ? selection : undefined,
    cursor,
    onCursor: setCursor,
  };

  return (
    <section className="flex min-h-0 min-w-0 flex-col">
      <header className="border-line flex flex-wrap items-end justify-between gap-3 border-b px-4 py-4 md:px-8">
        <div className="min-w-0">
          <h1 className="text-xl font-semibold">{t("board.title")}</h1>
          <p className="text-muted-fg mt-1 text-sm">{t("board.subtitle")}</p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <div role="search" aria-label={t("board.filters")} className="flex flex-wrap items-center gap-2">
            <InputGroup className="w-56">
              <SearchIcon aria-hidden className="text-muted-fg size-4" />
              <Input
                value={search}
                onValueChange={setSearch}
                aria-label={t("board.search")}
                placeholder={t("board.searchPlaceholder")}
                className="min-w-0 flex-1"
              />
              {search && (
                <InputClear aria-label={t("board.clearSearch")}>
                  <XIcon aria-hidden />
                </InputClear>
              )}
            </InputGroup>
            <Select
              value={projectId ?? ALL}
              onValueChange={(value) => {
                if (typeof value !== "string") return;
                if (value === ALL) void navigate({ to: "/board", search: (s) => s });
                else void navigate({ to: "/board/$projectId", params: { projectId: value }, search: (s) => s });
              }}
              items={[{ value: ALL, label: t("board.allProjects") }, ...projects.map((p) => ({ value: p.id, label: p.name }))]}
            >
              <SelectTrigger aria-label={t("board.project")} className="min-w-44 justify-between">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>{t("board.allProjects")}</SelectItem>
                {projects.map((p) => (
                  <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>
                ))}
              </SelectContent>
            </Select>
            <Select
              value={prefs.agent ?? ALL}
              onValueChange={(value) => update({ agent: isAgentKind(value) ? value : undefined })}
              items={[
                { value: ALL, label: t("board.allAgents") },
                ...Object.entries(AGENT_LABEL).map(([value, label]) => ({ value, label })),
              ]}
            >
              <SelectTrigger aria-label={t("board.agent")} className="min-w-36 justify-between">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>{t("board.allAgents")}</SelectItem>
                {Object.entries(AGENT_LABEL).map(([value, label]) => (
                  <SelectItem key={value} value={value}>{label}</SelectItem>
                ))}
              </SelectContent>
            </Select>
            <Select
              value={prefs.period}
              onValueChange={(value) => {
                const period = PERIODS.find((p) => p === value);
                if (period) update({ period });
              }}
              items={PERIODS.map((p) => ({ value: p, label: t(`board.period.${p}`) }))}
            >
              <SelectTrigger aria-label={t("board.period")} className="min-w-36 justify-between">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {PERIODS.map((p) => (
                  <SelectItem key={p} value={p}>{t(`board.period.${p}`)}</SelectItem>
                ))}
              </SelectContent>
            </Select>
            {labelOptions.length > 0 && (
              <Select
                value={label ?? ALL}
                onValueChange={(value) => setLabel(typeof value === "string" && value !== ALL ? value : undefined)}
                items={[{ value: ALL, label: t("board.allLabels") }, ...labelOptions.map((l) => ({ value: l, label: l }))]}
              >
                <SelectTrigger aria-label={t("board.labelFilter")} className="min-w-36 justify-between">
                  <TagIcon aria-hidden className="text-muted-fg size-3.5" />
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value={ALL}>{t("board.allLabels")}</SelectItem>
                  {labelOptions.map((l) => (
                    <SelectItem key={l} value={l}>{l}</SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
            <Select
              value={groupBy}
              onValueChange={(value) => {
                const next = GROUPINGS.find((g) => g === value);
                if (next) update({ groupBy: next });
              }}
              items={groupings.map((g) => ({ value: g, label: t(`board.grouping.${g}`) }))}
            >
              <SelectTrigger aria-label={t("board.groupBy")} title={t("board.groupBy")} className="min-w-36 justify-between">
                <Rows3Icon aria-hidden className="text-muted-fg size-3.5" />
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {groupings.map((g) => (
                  <SelectItem key={g} value={g}>{t(`board.grouping.${g}`)}</SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          <Button onClick={selection.active ? selection.stop : selection.start}>
            {selection.active ? <CheckIcon aria-hidden /> : <ListChecksIcon aria-hidden />}
            {t(selection.active ? "board.selectDone" : "board.select")}
          </Button>
        </div>
      </header>

      <div ref={area} className="flex min-h-0 flex-1 flex-col">
        {groupBy === "project" ? (
          <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-4 md:px-8">
            {[...projects.map((p) => ({ id: p.id, name: p.name })), { id: "none", name: t("board.noProject") }].map(
              (project) => (
                <ProjectLane
                  key={project.id}
                  name={project.name}
                  filter={{ ...filter, project: project.id }}
                  {...lane(project.id)}
                  view={view}
                />
              ),
            )}
          </div>
        ) : groupBy === "label" ? (
          <LabelLanes filter={filter} showProject={!projectId} lane={lane} view={view} />
        ) : (
          <BoardColumns
            filter={filter}
            pageSize={BOARD_PAGE}
            {...view}
            showProject={!projectId}
            className="min-h-0 flex-1 p-4 md:px-8"
          />
        )}
      </div>
      {selection.active && selection.selected.size > 0 && <BulkBar selection={selection} />}
    </section>
  );
}

const MOVES: Record<string, CursorMove> = {
  j: "down",
  ArrowDown: "down",
  k: "up",
  ArrowUp: "up",
  h: "left",
  ArrowLeft: "left",
  l: "right",
  ArrowRight: "right",
};

const cardsIn = (scope: ParentNode) => [...scope.querySelectorAll<HTMLElement>("[data-task-card]")];

/** Os ids de cada coluna de um grupo, na ordem da tela; colunas recolhidas ficam vazias. */
const gridOf = (root: Element) =>
  [...root.querySelectorAll("[data-board-column]")].map((list) => cardsIn(list).map((card) => card.dataset.taskCard!));

/**
 * Teclas do quadro (`BOARD_SHORTCUTS`): j/k e ↓/↑ na coluna, h/l e ←/→ entre colunas, Enter
 * abre, x marca e Esc limpa. Valem fora de campos de texto, diálogos e menus; as setas só com
 * o foco num cartão (ou em lugar nenhum), para não roubar as de outros controles.
 */
function useBoardKeys(
  area: React.RefObject<HTMLElement | null>,
  options: { cursor: string | null; setCursor: (id: string | null) => void; selection: Selection; enabled: boolean },
) {
  const navigate = useNavigate();
  const latest = useRef(options);
  latest.current = options;
  const { enabled } = options;

  useEffect(() => {
    if (!enabled) return;
    const listener = (event: KeyboardEvent) => {
      const container = area.current;
      if (!container || event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey) return;
      if (isTypingTarget(event.target)) return;
      // Diálogos, menus e listas de opções abertas (a lateral tem um listbox fixo, por isso o gatilho).
      const popup = "dialog[open], [role='dialog'], [role='alertdialog'], [role='menu'], [aria-haspopup][aria-expanded='true']";
      if (document.querySelector(popup)) return;
      // Um cartão sendo arrastado fica com as teclas.
      if (container.querySelector("[data-moving]")) return;
      const { cursor, setCursor, selection } = latest.current;
      const target = event.target instanceof Element ? event.target : null;
      const onCard = !!target?.closest("[data-task-card]") && container.contains(target);
      const idle = !target || target === document.body || target === document.documentElement;

      // O cartão em foco: de preferência o que tem o foco do navegador (as faixas por
      // etiqueta repetem cartões), senão o primeiro com esse id.
      const focused = document.activeElement?.closest<HTMLElement>("[data-task-card]");
      const card =
        cursor === null
          ? undefined
          : focused?.dataset.taskCard === cursor && container.contains(focused)
            ? focused
            : cardsIn(container).find((el) => el.dataset.taskCard === cursor);

      const move = MOVES[event.key];
      if (move) {
        if (event.key.startsWith("Arrow") && !onCard && !idle) return;
        const root =
          card?.closest("[data-board-root]") ??
          [...container.querySelectorAll("[data-board-root]")].find((r) => cardsIn(r).length > 0);
        if (!root) return;
        const next = moveCursor(gridOf(root), card ? cursor : null, move);
        if (!next) return;
        event.preventDefault();
        setCursor(next);
        const el = cardsIn(root).find((c) => c.dataset.taskCard === next);
        el?.querySelector<HTMLElement>("a[href]")?.focus();
        return;
      }
      if (!card || !cursor) return;
      if (event.key === "Enter") {
        // Em botões e caixas do cartão, o Enter é deles.
        if (!idle && !(onCard && !target!.closest("button, [role='checkbox'], [role='button']"))) return;
        event.preventDefault();
        void navigate({ to: "/tasks/$taskId", params: { taskId: cursor }, search: (s) => s });
      } else if (event.key === "x") {
        event.preventDefault();
        const column = card.closest("[data-board-column]");
        const ids = column ? cardsIn(column).map((c) => c.dataset.taskCard!) : [cursor];
        if (!selection.active) selection.start();
        selection.pick(ids, cursor, !selection.selected.has(cursor), false);
      } else if (event.key === "Escape") {
        setCursor(null);
        if (card.contains(document.activeElement)) (document.activeElement as HTMLElement).blur();
      }
    };
    window.addEventListener("keydown", listener);
    return () => window.removeEventListener("keydown", listener);
  }, [enabled, area, navigate]);
}

const NONE: ReadonlySet<string> = new Set();

/**
 * A seleção do quadro: só ids em memória. As colunas continuam vindo do daemon, e um id que
 * some de todas as colunas carregadas sai da seleção.
 */
function useSelection(): Selection {
  const [active, setActive] = useState(false);
  const [selected, setSelected] = useState(NONE);
  const [sources, setSources] = useState<Record<string, Map<string, Task>>>({});
  const anchor = useRef<string | null>(null);

  const stop = useCallback(() => {
    setActive(false);
    setSelected(NONE);
    anchor.current = null;
  }, []);

  const set = useCallback((ids: readonly string[], on: boolean) => {
    setSelected((current) => {
      const next = new Set(current);
      for (const id of ids) {
        if (on) next.add(id);
        else next.delete(id);
      }
      return next;
    });
  }, []);

  const register = useCallback((source: string, tasks: Map<string, Task>) => {
    setSources((current) => ({ ...current, [source]: tasks }));
    return () =>
      setSources((current) => {
        const { [source]: _, ...rest } = current;
        return rest;
      });
  }, []);

  const present = useMemo(() => {
    const all = new Map<string, Task>();
    for (const tasks of Object.values(sources)) for (const [id, task] of tasks) all.set(id, task);
    return all;
  }, [sources]);

  useEffect(() => {
    setSelected((current) => pruneSelection(current, new Set(present.keys())));
  }, [present]);

  useEffect(() => {
    if (!active) return;
    const onKey = (event: KeyboardEvent) => {
      // Esc fecha antes o menu ou o diálogo que estiver aberto.
      if (event.key !== "Escape" || event.defaultPrevented) return;
      if (document.querySelector("[role='dialog'], [role='alertdialog'], [role='menu']")) return;
      stop();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [active, stop]);

  return {
    active,
    selected,
    start: () => setActive(true),
    stop,
    set,
    pick: (column, id, on, range) => {
      set(range ? rangeIds(column, anchor.current, id) : [id], on);
      anchor.current = id;
    },
    register,
    tasks: () => [...selected].flatMap((id) => present.get(id) ?? []),
  };
}
