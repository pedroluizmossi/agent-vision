import type { ModelInfo } from "@/api";

/**
 * Os modelos que um seletor lista: o catálogo sem os bloqueados (`blocked`, marcados pelo daemon), menos o já
 * escolhido, que continua à vista com o nome (um preset antigo que o usa). Pedir um bloqueado é recusado no envio.
 */
export function visibleModels(catalog: readonly ModelInfo[], chosen?: string | null): ModelInfo[] {
  return catalog.filter((m) => !m.blocked || m.id === chosen);
}
