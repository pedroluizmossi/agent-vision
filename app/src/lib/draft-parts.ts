// As partes que esperam no campo, uma por chip: o que foi citado com @ (lido no envio) e o que voltou de uma mensagem já enviada.
import { contextKey, type ContextOption } from "./context/registry";
import type { MessagePart } from "@/bindings/core";

export type DraftPart =
  | { kind: "pick"; option: ContextOption }
  /** Vai como está. `recalled`: veio pelo ↑, e sai se ele passar para outro pedido. */
  | { kind: "part"; part: MessagePart; recalled?: boolean };

export const NO_PARTS: DraftPart[] = [];

/** O que o item cita, para o mesmo não entrar duas vezes; `null` quando não dá para saber. */
export function draftKey(item: DraftPart): string | null {
  if (item.kind === "pick") return contextKey(item.option.ref);
  return item.part.type === "reference" && item.part.target ? contextKey(item.part.target) : null;
}

export const isReference = (item: DraftPart) => item.kind === "pick" || item.part.type === "reference";

/** Quantas referências e quantas partes de plugin o daemon aceita numa mensagem. */
export const MAX_REFERENCES = 5;
export const MAX_PLUGINS = 5;

/** Quantos itens passam do limite. Eles ficam no campo, e o envio espera alguém tirá-los. */
export const excess = (items: readonly DraftPart[]) => ({
  references: Math.max(0, items.filter(isReference).length - MAX_REFERENCES),
  plugins: Math.max(0, items.filter((item) => item.kind === "part" && item.part.type === "plugin").length - MAX_PLUGINS),
});

/** Uma mensagem tem uma tela, um planejamento e uma pergunta respondida: a que chega toma o lugar da que estava. */
const SINGLE: ReadonlySet<MessagePart["type"]> = new Set(["screen", "plan", "answer"]);

/** Junta partes às do campo, sem repetir. */
export function addParts(items: readonly DraftPart[], parts: readonly MessagePart[], recalled = false): DraftPart[] {
  const out = [...items];
  for (const part of parts) {
    const next: DraftPart = { kind: "part", part, ...(recalled && { recalled }) };
    const key = draftKey(next);
    const same = JSON.stringify(part);
    const at = out.findIndex((item) => (key !== null && draftKey(item) === key)
      || (item.kind === "part" && (JSON.stringify(item.part) === same || (SINGLE.has(part.type) && item.part.type === part.type))));
    if (at < 0) out.push(next);
    else if (SINGLE.has(part.type)) out[at] = next;
  }
  return out;
}

/** A parte cabe no campo, ou já está nele. */
export function fits(items: readonly DraftPart[], part: MessagePart): boolean {
  const before = excess(items);
  const after = excess(addParts(items, [part]));
  return after.references <= before.references && after.plugins <= before.plugins;
}

const isRecord = (value: unknown): value is Record<string, unknown> => !!value && typeof value === "object" && !Array.isArray(value);

/** Confere o que veio do armazenamento. */
export function readDraftParts(raw: unknown): DraftPart[] {
  return (Array.isArray(raw) ? raw : []).filter((item): item is DraftPart => isRecord(item) && (
    item.kind === "pick" ? isRecord(item.option) && typeof item.option.label === "string" && isRecord(item.option.ref)
      : item.kind === "part" && isRecord(item.part) && typeof item.part.type === "string"));
}
