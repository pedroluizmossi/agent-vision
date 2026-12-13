// O Quadro (ADR 0024): Plano, Trabalho e Execuções, com busca e projeto comuns e o detalhe do item ao
// lado. Cada visão cuida dos próprios filtros; a visão e o item abertos ficam na URL.
import { useActionHandler } from "@/lib/actions";
import { isPlannedTarget } from "@/lib/actions/planned";
import { useEffect, useState } from "react";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Menu, MenuContent, MenuContextTrigger, MenuItem } from "@ui-sdk/react/menu";
import { Input, InputClear, InputGroup } from "@ui-sdk/react/input";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { SearchIcon, XIcon } from "lucide-react";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { BOARD_VIEWS, validateBoardSearch, type BoardViewId } from "@/lib/board-view-search";
import { cx } from "@/lib/cx";
import { useProjects } from "@/lib/daemon";
import { ExecutionsView } from "./board/executions/ExecutionsView";
import { PlanView } from "./board/plan/PlanView";
import { WorkItemPanel } from "./board/plan/WorkItemPanel";
import { WorkView } from "./board/work/WorkView";

const ALL = "all";
const VIEW = { plan: PlanView, work: WorkView, executions: ExecutionsView } as const;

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
  const search = validateBoardSearch(useSearch({ strict: false }) as Record<string, unknown>);
  // A última visão usada vale quando a URL não diz qual abrir.
  const [stored, setStored] = usePersistentState<BoardViewId | null>("av.boardView", null);
  const view = search.view ?? BOARD_VIEWS.find((v) => v === stored) ?? "work";
  const [text, setText] = useState("");
  const q = useDebounced(text.trim(), 250);
  const go = (next: { projectId?: string; view?: BoardViewId; item?: string | null }) => {
    const project = "projectId" in next ? next.projectId : projectId;
    const item = next.item === undefined ? search.item : (next.item ?? undefined);
    const to = project ? "/board/$projectId" : "/board";
    void navigate({
      to,
      params: project ? { projectId: project } : {},
      search: (s: Record<string, unknown>) => ({ ...s, view: next.view ?? view, item }),
    } as Parameters<typeof navigate>[0]);
  };
  // Com o quadro aberto, abrir um item planejado mostra o detalhe aqui, na visão atual.
  useActionHandler("planned.open", ({ payload }) => {
    if (!isPlannedTarget(payload)) return false;
    go({ item: payload.item.id });
  });
  const Current = VIEW[view];
  const changeView = (next: BoardViewId) => {
    setStored(next);
    go({ view: next, item: null });
  };
  return (
    <section className="flex min-h-0 min-w-0 flex-col">
      <header className="border-line flex flex-wrap items-center gap-3 border-b px-4 py-3 md:px-8">
        <Menu>
          <MenuContextTrigger aria-label={t("board.views")} tabIndex={0}>
            <h1 className="text-xl font-semibold">{t("board.title")}</h1>
          </MenuContextTrigger>
          <MenuContent>
            {BOARD_VIEWS.map((v) => (
              <MenuItem key={v} onSelect={() => changeView(v)} disabled={v === view}>{t(`board.view.${v}`)}</MenuItem>
            ))}
          </MenuContent>
        </Menu>
        <SegmentedControl
          aria-label={t("board.views")}
          value={view}
          onValueChange={(value) => {
            const next = BOARD_VIEWS.find((v) => v === value);
            if (!next) return;
            changeView(next);
          }}
        >
          <SegmentedControlIndicator />
          {BOARD_VIEWS.map((v) => (
            <SegmentedControlItem key={v} value={v}>{t(`board.view.${v}`)}</SegmentedControlItem>
          ))}
        </SegmentedControl>
        <div role="search" aria-label={t("board.filters")} className="ms-auto flex flex-wrap items-center gap-2">
          <InputGroup className="w-56">
            <SearchIcon aria-hidden className="text-muted-fg size-4" />
            <Input
              value={text}
              onValueChange={setText}
              aria-label={t("board.search")}
              placeholder={t(`board.searchIn.${view}`)}
              className="min-w-0 flex-1"
            />
            {text && (
              <InputClear aria-label={t("board.clearSearch")}>
                <XIcon aria-hidden />
              </InputClear>
            )}
          </InputGroup>
          <Select
            value={projectId ?? ALL}
            onValueChange={(value) => {
              if (typeof value === "string") go({ projectId: value === ALL ? undefined : value, item: null });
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
        </div>
      </header>
        <div className="flex min-h-0 flex-1">
          <div className={cx("flex min-h-0 min-w-0 flex-1 flex-col", search.item && "max-lg:hidden")}>
            <Current projectId={projectId} q={q || undefined} itemId={search.item} onItem={(item) => go({ item })} />
          </div>
          {search.item && <WorkItemPanel itemId={search.item} onClose={() => go({ item: null })} />}
        </div>
    </section>
  );
}
