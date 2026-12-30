import {
  createTransfer,
  definePrimitive,
  type TransferDraft,
  type TransferLists,
  type TransferMessage,
} from "@ui-sdk/core";
import { findMove } from "./find-move";

export type BlocksOptions = {
  lists?: TransferLists;
  /** A nova arrumação, ao soltar um bloco (dentro da mesma lista ou em outra). */
  onChange?: (lists: TransferLists) => void;
  /** Ordem das listas para as setas Esquerda e Direita. */
  order?: () => string[];
  itemLabel?: (key: string) => string | undefined;
  listLabel?: (list: string) => string | undefined;
  message?: (message: TransferMessage) => string;
};

// Como o `board`, as listas vêm de fora (aqui, a preferência de layout). Diferente dele, reordenar
// na mesma lista também vale, e o teclado move: Espaço pega, setas levam, Espaço solta.
export const blocks = definePrimitive({
  name: "blocks",
  options: {
    lists: "value",
    onChange: "callback",
    order: "action",
    itemLabel: "action",
    listLabel: "action",
    message: "action",
  },
  controlled: [],
  state: (options: BlocksOptions) => ({
    lists: options.lists ?? {},
    moving: null as TransferDraft | null,
  }),
  sync: (options) => ({ lists: options.lists ?? {} }),
  api: (context) => {
    const transfer = createTransfer(context, {
      key: "lists",
      draft: "moving",
      set: (lists) => {
        context.options().onChange?.(lists);
        return false;
      },
      order: () => context.options().order?.() ?? Object.keys(context.store.get().lists),
      label: (key) => context.options().itemLabel?.(key),
      listLabel: (list) => context.options().listLabel?.(list),
      message: (message) => context.options().message?.(message) ?? "",
    });
    const items = () => Object.values(context.store.get().lists).flat()
      .map((key) => ({ value: key, label: context.options().itemLabel?.(key) ?? key }));
    /** Leva um bloco para o começo de outra lista, sem arrastar. */
    const moveItem = (item: string, list: string) => {
      const { key, to } = findMove(context.store.get().lists, item, list, {
        item: context.options().itemLabel, list: context.options().listLabel,
      });
      transfer.move(key, to, 0);
      return `Asked to move "${item}" to "${list}".`;
    };
    return { transfer, items, moveItem };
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
      attrs: (state, { key }) => ({
        "data-over": state.moving && state.moving.from !== key && state.moving.lists[key]?.includes(state.moving.key) ? "" : undefined,
      }),
      bind: (el, { api, key }) => api.transfer.bindList(el, key),
    }),
    item: slot<{ value: string }>({
      props: { value: "string" },
      role: "listitem",
      attrs: (state, { key, api }) => ({
        "data-moving": api.transfer.moving(state, key) ? "" : undefined,
      }),
      on: {
        pointerdown: (event, { api, key }) => {
          // Os botões do bloco (mostrar/esconder) ficam com os próprios cliques.
          if (event.button !== 0 || (event.target as Element).closest("button")) return;
          api.transfer.pointerdown(event, key);
        },
        keydown: (event, { api, key }) => {
          if ((event.target as Element).closest("button")) return;
          api.transfer.keydown(event, key);
        },
      },
      bind: (el, { api, key }) => api.transfer.bindItem(el, key),
    }),
  }),
  agent: { actions: ["moveItem"], items: (api) => api.items() },
});
