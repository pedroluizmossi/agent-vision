import {
  createTransfer,
  definePrimitive,
  type TransferDraft,
  type TransferLists,
  type TransferMessage,
} from "@ui-sdk/core";

export type BlocksOptions = {
  lists?: TransferLists;
  /** A nova arrumação, ao soltar um bloco (dentro da mesma lista ou em outra). */
  onChange?: (lists: TransferLists) => void;
  /** Ordem das listas para as setas Esquerda e Direita. */
  order?: () => string[];
  /** Se a lista recebe o bloco; sem isto, qualquer uma recebe. */
  accepts?: (key: string, list: string) => boolean;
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
    accepts: "action",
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
    const accepts = (key: string, list: string) => context.options().accepts?.(key, list) ?? true;
    const transfer = createTransfer(context, {
      key: "lists",
      draft: "moving",
      set: (lists) => {
        context.options().onChange?.(lists);
        return false;
      },
      order: () => context.options().order?.() ?? Object.keys(context.store.get().lists),
      accepts,
      label: (key) => context.options().itemLabel?.(key),
      listLabel: (list) => context.options().listLabel?.(list),
      message: (message) => context.options().message?.(message) ?? "",
    });
    return { transfer, accepts };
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
      attrs: (state, { key, api }) => ({
        // A lista que não recebe o bloco em movimento, para a tela apagá-la.
        "data-refuses": state.moving && !api.accepts(state.moving.key, key) ? "" : undefined,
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
  agent: { actions: [] },
});
