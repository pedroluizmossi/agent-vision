// A resposta de um passo que divide o trabalho, lida como lista: quem diz qual campo é a lista, o nome de cada item e de quem ele
// espera é o laço que a consome (`for_each`, `item_id`, `item_needs`). Assim qualquer workflow ganha os cartões, sem nome fixo de campo.
import { fieldText, type WorkflowDoc } from "@/lib/workflow-doc";

export type ListItem = Record<string, unknown>;

export interface StepList {
  /** Onde a lista está na resposta. */
  path: string[];
  items: ListItem[];
  /** O campo com o nome do item e o campo com os nomes de quem ele espera. */
  id?: string;
  needs?: string;
  /** Os campos em que o formato só aceita alguns valores, como o nível. */
  choices: Record<string, string[]>;
  /** O campo que diz o nível do modelo de cada item. */
  level?: string;
  /** O menor número de itens que o formato aceita. */
  min: number;
  /** O resto da resposta, como um resumo. */
  rest: [string, unknown][];
}

const record = (value: unknown): ListItem | undefined =>
  value && typeof value === "object" && !Array.isArray(value) ? (value as ListItem) : undefined;

const at = (value: unknown, path: readonly string[]) => path.reduce<unknown>((inner, key) => record(inner)?.[key], value);

/** A lista que a resposta `json` do passo `stepId` entrega a um laço; `null` quando ela não é uma lista de objetos. */
export function stepList(doc: WorkflowDoc, stepId: string | undefined, json: unknown): StepList | null {
  if (!stepId || json == null) return null;
  for (const loop of doc.steps) {
    const from = /^\{\{\s*steps\.(\w+)\.json((?:\.\w+)*)\s*\}\}$/.exec(fieldText(loop.fields, "for_each")?.trim() ?? "");
    if (from?.[1] !== stepId) continue;
    const path = from[2]!.split(".").filter(Boolean);
    const list = at(json, path);
    if (!Array.isArray(list) || list.length === 0 || !list.every((item) => record(item))) return null;
    const schema = path.reduce<unknown>(
      (inner, key) => record(record(inner)?.properties)?.[key],
      record(doc.steps.find((step) => step.id === stepId)?.fields.output)?.schema,
    );
    const fields = record(record(record(schema)?.items)?.properties) ?? {};
    const choices = Object.fromEntries(
      Object.entries(fields).flatMap(([name, field]) => {
        const values = record(field)?.enum;
        return Array.isArray(values) && values.every((v) => typeof v === "string") ? [[name, values as string[]]] : [];
      }),
    );
    const min = record(schema)?.minItems;
    return {
      path,
      items: list as ListItem[],
      id: fieldText(loop.fields, "item_id"),
      needs: fieldText(loop.fields, "item_needs"),
      choices,
      level: /^\{\{\s*item\.(\w+)\s*\}\}$/.exec(fieldText(loop.fields, "level")?.trim() ?? "")?.[1],
      min: typeof min === "number" ? min : 0,
      rest: path.length === 1 ? Object.entries(record(json) ?? {}).filter(([key]) => key !== path[0]) : [],
    };
  }
  return null;
}

export const itemName = (list: StepList, item: ListItem) => (list.id && typeof item[list.id] === "string" ? (item[list.id] as string) : undefined);

/** De quem o item espera, pelo nome. */
export function itemNeeds(list: StepList, item: ListItem): string[] {
  const needs = list.needs ? item[list.needs] : undefined;
  return Array.isArray(needs) ? needs.filter((name): name is string => typeof name === "string") : [];
}

/** A resposta com outra lista no lugar, sem mexer na original. */
export function withItems(json: unknown, path: readonly string[], items: ListItem[]): unknown {
  const [key, ...inner] = path;
  return key === undefined ? items : { ...record(json), [key]: withItems(record(json)?.[key], inner, items) };
}

/** Os itens sem o da posição `index`; quem esperava por ele deixa de esperar. */
export function withoutItem(list: StepList, index: number): ListItem[] {
  const gone = itemName(list, list.items[index]!);
  return list.items.filter((_, i) => i !== index).map((item) => {
    const needs = itemNeeds(list, item);
    return list.needs && gone !== undefined && needs.includes(gone) ? { ...item, [list.needs]: needs.filter((name) => name !== gone) } : item;
  });
}

/** O nome de um campo para a pessoa: `pronto_quando` vira "Pronto quando". */
export function fieldLabel(key: string): string {
  const words = key.replace(/_+/g, " ").trim();
  return words.charAt(0).toUpperCase() + words.slice(1);
}
