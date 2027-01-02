// Quem pediu: as opções dos filtros da busca, das listas, do índice da conversa e do uso.
import type { MessageOrigin } from "@/bindings/core";

/** `unknown`: a mensagem não diz quem pediu. */
export const ORIGINS = ["user", "agent", "workflow", "automation", "plugin", "system", "unknown"] as const;
export type Origin = (typeof ORIGINS)[number];

/** Uma origem que uma versão mais nova gravou conta como não sabida. */
export const originOf = (origin: MessageOrigin | null | undefined): Origin => (origin && origin !== "other" ? origin : "unknown");

/** O filtro na URL e no que ficou guardado. Fora da lista, não vale. */
export const readOrigin = (value: unknown): Origin | undefined => ORIGINS.find((origin) => origin === value);
