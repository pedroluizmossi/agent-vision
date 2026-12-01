import { useRef, type RefObject } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useActionHandler, type ActionContext } from "@/lib/actions";
import { moveCursor, type CursorMove } from "@/lib/board";
import { taskSearch, type Selection } from "./list-view";

const rowsIn = (scope: ParentNode) => [...scope.querySelectorAll<HTMLElement>("[data-task-row]")];

/**
 * Teclas da lista (ações `board.*`, escopo `board`): j/k e ↓/↑ andam pelas linhas, h/l e ←/→ passam
 * de grupo, Enter abre, x marca e Esc limpa. O despacho já ignora campos de texto, diálogos e menus; as
 * setas só valem com o foco numa linha (ou em lugar nenhum), para não roubar as de outros controles.
 */
export function useBoardKeys(
  area: RefObject<HTMLElement | null>,
  options: { cursor: string | null; setCursor: (id: string | null) => void; selection: Selection },
) {
  const navigate = useNavigate();
  const latest = useRef(options);
  latest.current = options;

  const read = (ctx: ActionContext) => {
    const container = area.current;
    if (!container) return null;
    const { cursor } = latest.current;
    const target = ctx.event?.target instanceof Element ? ctx.event.target : null;
    const onRow = !!target?.closest("[data-task-row]") && container.contains(target);
    const idle = !target || target === document.body || target === document.documentElement;
    // De preferência a linha que tem o foco do navegador (as faixas por etiqueta repetem tarefas),
    // senão a primeira com esse id.
    const focused = document.activeElement?.closest<HTMLElement>("[data-task-row]");
    const row =
      cursor === null
        ? undefined
        : focused?.dataset.taskRow === cursor && container.contains(focused)
          ? focused
          : rowsIn(container).find((el) => el.dataset.taskRow === cursor);
    return { container, cursor, target, onRow, idle, row };
  };

  const move = (direction: CursorMove) => (ctx: ActionContext) => {
    const state = read(ctx);
    if (!state) return false;
    const { container, onRow, idle, row } = state;
    if (ctx.event?.key.startsWith("Arrow") && !onRow && !idle) return false;
    const groups = [...container.querySelectorAll("[data-board-column]")].map(rowsIn);
    const group = row ? groups.findIndex((rows) => rows.includes(row)) : -1;
    const at = row && group >= 0 ? { group, row: groups[group]!.indexOf(row) } : null;
    const next = moveCursor(groups.map((rows) => rows.length), at, direction);
    const target = next && groups[next.group]?.[next.row];
    if (!target) return false;
    latest.current.setCursor(target.dataset.taskRow!);
    target.querySelector<HTMLElement>("[data-task-link]")?.focus();
    return true;
  };

  useActionHandler("board.down", move("down"));
  useActionHandler("board.up", move("up"));
  useActionHandler("board.left", move("left"));
  useActionHandler("board.right", move("right"));
  useActionHandler("board.open", (ctx) => {
    const state = read(ctx);
    if (!state?.row || !state.cursor) return false;
    // Nos outros controles da linha, o Enter é deles.
    const control = state.target?.closest("a, button, [role='checkbox'], [role='button']");
    if (!state.idle && !(state.onRow && (!control || control.matches("[data-task-link]")))) return false;
    void navigate({ to: "/tasks/$taskId", params: { taskId: state.cursor }, search: taskSearch });
  });
  useActionHandler("board.select", (ctx) => {
    const state = read(ctx);
    if (!state?.row || !state.cursor) return false;
    const { selection } = latest.current;
    const group = state.row.closest("[data-board-column]");
    const ids = group ? rowsIn(group).map((r) => r.dataset.taskRow!) : [state.cursor];
    if (!selection.active) selection.start();
    selection.pick(ids, state.cursor, !selection.selected.has(state.cursor), false);
  });
  useActionHandler("board.clear", (ctx) => {
    const { cursor, selection, setCursor } = latest.current;
    const state = read(ctx);
    if (!state || (cursor === null && !selection.active)) return false;
    selection.stop();
    setCursor(null);
    if (state.row?.contains(document.activeElement)) (document.activeElement as HTMLElement).blur();
  });
}
