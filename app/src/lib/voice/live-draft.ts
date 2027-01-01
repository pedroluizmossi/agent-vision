/**
 * Controla o trecho que o ditado escreve ao vivo no rascunho da conversa.
 *
 * - Enquanto a pessoa fala, cada parcial atualiza só o trecho inserido por este ditado, preservando o texto que já
 *   estava na caixa (inclusive edições feitas antes ou depois dele).
 * - Ao cancelar (`Esc`, botão X ou saída da conversa), o trecho não confirmado sai da caixa e o rascunho volta como
 *   estava.
 */
export interface LiveSlot {
  /** Rascunho original antes da primeira escrita deste ditado. */
  previous: string;
  /** Onde o trecho inserido (com separador) começa no texto atual. */
  start: number;
  /** Separador colocado antes do texto ditado (`""` ou `"\n\n"`). */
  separator: string;
  /** Último texto ditado gravado na caixa (sem o separador). */
  written: string;
}

function locate(current: string, slot: LiveSlot): number {
  const expected = slot.separator + slot.written;
  if (current.slice(slot.start, slot.start + expected.length) === expected) return slot.start;
  return current.lastIndexOf(expected);
}

/** Atualiza (ou inicia) o trecho ditado ao vivo dentro do rascunho atual. */
export function applyLive(current: string, slot: LiveSlot | null, chunk: string): { text: string; slot: LiveSlot | null } {
  if (!chunk) {
    if (!slot) return { text: current, slot: null };
    return { text: revertLive(current, slot), slot: null };
  }
  if (!slot) {
    if (current.trim()) {
      const base = current.trimEnd();
      const separator = "\n\n";
      return {
        text: `${base}${separator}${chunk}`,
        slot: { previous: current, start: base.length, separator, written: chunk },
      };
    }
    return {
      text: chunk,
      slot: { previous: current, start: 0, separator: "", written: chunk },
    };
  }
  const at = locate(current, slot);
  if (at >= 0) {
    const end = at + slot.separator.length + slot.written.length;
    return {
      text: current.slice(0, at) + slot.separator + chunk + current.slice(end),
      slot: { ...slot, start: at, written: chunk },
    };
  }
  // O usuário apagou tudo enquanto falava: recomeça do início.
  if (!current) {
    return {
      text: chunk,
      slot: { previous: "", start: 0, separator: "", written: chunk },
    };
  }
  // O usuário editou o próprio trecho ditado à mão: não sobrescreve a edição dele.
  return { text: current, slot };
}

/** Remove o trecho ditado ao vivo que não foi confirmado, preservando o resto do rascunho. */
export function revertLive(current: string, slot: LiveSlot | null): string {
  if (!slot) return current;
  const expected = slot.separator + slot.written;
  const intact = (slot.separator ? slot.previous.trimEnd() : "") + expected;
  if (current === intact) return slot.previous;
  const at = locate(current, slot);
  if (at < 0) return current;
  return current.slice(0, at) + current.slice(at + expected.length);
}
