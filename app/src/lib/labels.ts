/** Máximo de etiquetas por tarefa (o daemon recusa mais). */
export const MAX_LABELS = 10;
/** Máximo de caracteres de uma etiqueta. */
export const MAX_LABEL_LEN = 32;

/**
 * A mesma normalização do daemon (`normalize_label`): sem espaços nas pontas, minúsculas e
 * espaços internos virando `-`. `""` se sobrar vazia; `null` se for inválida.
 */
export function normalizeLabel(text: string): string | null {
  const label = text.trim().split(/\s+/).filter(Boolean).join("-").toLowerCase();
  if (!label) return "";
  if ([...label].length > MAX_LABEL_LEN) return null;
  return /^[\p{L}\p{N}._-]+$/u.test(label) ? label : null;
}
