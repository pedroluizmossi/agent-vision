import {
  createTransfer,
  definePrimitive,
  type TransferDraft,
  type TransferLists,
  type TransferMessage,
  type TransferReason,
} from "@ui-sdk/core";
import { findMove } from "./find-move";

export type BoardMove = { key: string; from: string; to: string; reason: TransferReason };

export type BoardOptions = {
  lists?: TransferLists;
  onMove?: (move: BoardMove) => void;
  accepts?: (key: string, from: string, to: string) => boolean;
  itemLabel?: (key: string) => string | undefined;
  listLabel?: (list: string) => string | undefined;
  message?: (message: TransferMessage) => string;
};

const listOf = (lists: TransferLists, key: string) =>
  Object.keys(lists).find((list) => lists[list]!.includes(key));

// As listas vêm de fora (o estado das tarefas é do daemon): soltar um cartão só pede a
// mudança por `onMove`, e o cartão volta ao lugar até quem manda nas listas atualizá-las.
export const board = definePrimitive({
  name: "board",
  options: {
    lists: "value",
    onMove: "callback",
    accepts: "action",
    itemLabel: "action",
    listLabel: "action",
    message: "action",
  },
  controlled: [],
  state: (options: BoardOptions) => ({
    lists: options.lists ?? {},
    moving: null as TransferDraft | null,
  }),
  sync: (options) => ({ lists: options.lists ?? {} }),
  api: (context) => {
    const accepts = (key: string, list: string) => {
      const from = listOf(context.store.get().lists, key);
      if (!from) return false;
      return from === list || (context.options().accepts?.(key, from, list) ?? true);
    };
    const transfer = createTransfer(context, {
      key: "lists",
      draft: "moving",
      set: (_lists, { key, from, to, reason }) => {
        if (from !== to) context.options().onMove?.({ key, from, to, reason });
        return false;
      },
      accepts,
      label: (key) => context.options().itemLabel?.(key),
      listLabel: (list) => context.options().listLabel?.(list),
      message: (message) => context.options().message?.(message) ?? "",
    });
    const cards = () => Object.values(context.store.get().lists).flat()
      .map((key) => ({ value: key, label: context.options().itemLabel?.(key) ?? key }));
    /** Pede a mudança sem arrastar, com o cartão e a coluna pela chave ou pelo nome. */
    const moveCard = (card: string, column: string) => {
      const { key, to } = findMove(context.store.get().lists, card, column, {
        item: context.options().itemLabel, list: context.options().listLabel, accepts,
      });
      transfer.move(key, to, 0);
      return `Asked to move "${card}" to "${column}".`;
    };
    return { transfer, accepts, cards, moveCard };
  },
  slots: (slot) => ({
    root: slot<{}, { lists: TransferLists; moving: string | null }>({
      role: "group",
      state: (state, { api }) => ({
        lists: api.transfer.lists(state),
        moving: state.moving?.key ?? null,
      }),
      attrs: (state) => ({ "data-moving": state.moving ? "" : undefined }),
    }),
    list: slot<{ value: string }>({
      props: { value: "string" },
      role: "list",
      attrs: (state, { key, api }) => {
        const moving = state.moving;
        const target = !!moving && moving.from !== key && api.accepts(moving.key, key);
        return {
          "data-accepts": target ? "" : undefined,
          "data-over": target && moving.lists[key]?.includes(moving.key) ? "" : undefined,
        };
      },
      bind: (el, { api, key }) => api.transfer.bindList(el, key),
    }),
    card: slot<{ value: string }>({
      props: { value: "string" },
      role: "listitem",
      attrs: (state, { key, api }) => ({
        "data-moving": api.transfer.moving(state, key) ? "" : undefined,
      }),
      on: {
        pointerdown: (event, { api, key }) => {
          // Os controles do cartão (menu de ações, caixa de seleção) ficam com os seus próprios cliques.
          if (event.button !== 0 || (event.target as Element).closest("button, [role='menu'], [role='checkbox']")) return;
          api.transfer.pointerdown(event, key);
        },
      },
      bind: (el, { api, key }) => api.transfer.bindItem(el, key),
    }),
  }),
  agent: { actions: ["moveCard"], items: (api) => api.cards() },
});
