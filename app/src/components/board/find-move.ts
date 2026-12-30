import type { TransferLists } from "@ui-sdk/core";

/** A lista e o item que um agent nomeia, pela chave ou pelo nome na tela. */
export function findMove(lists: TransferLists, item: string, list: string, names: {
  item?: (key: string) => string | undefined;
  list?: (key: string) => string | undefined;
  accepts?: (key: string, list: string) => boolean;
}) {
  const same = (a: string | undefined, b: string) => a?.trim().toLowerCase() === b.trim().toLowerCase();
  const keys = Object.values(lists).flat();
  const items = keys.includes(item) ? [item] : keys.filter((key) => same(names.item?.(key), item));
  if (items.length !== 1) {
    const known = items.length ? items : keys;
    throw new Error(`${items.length ? "More than one" : "No"} item "${item}". Items: ${known.map((key) => `${names.item?.(key) ?? key} (${key})`).join(", ")}.`);
  }
  const [key] = items as [string];
  const ids = Object.keys(lists);
  const named = ids.includes(list) ? [list] : ids.filter((id) => same(names.list?.(id), list));
  // Com faixas, várias colunas têm o mesmo nome: vale a que aceita o item.
  const open = ids.filter((id) => !lists[id]!.includes(key) && (names.accepts?.(key, id) ?? true));
  const to = named.find((id) => open.includes(id));
  if (!to) {
    throw new Error(`"${item}" can't go to "${list}". It can go to: ${open.map((id) => names.list?.(id) ?? id).join(", ") || "nowhere"}.`);
  }
  return { key, to };
}
