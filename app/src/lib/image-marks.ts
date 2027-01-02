/**
 * Os marcadores `[Imagem 1]` do campo de mensagem: dizem no texto onde cada imagem anexada entra e em que ordem. O
 * número é a posição entre as imagens da mensagem, a mesma da miniatura. O rascunho sobrevive à troca de idioma, por
 * isso a leitura aceita os dois.
 */
const MARK = /\[(Imagem|Image) (\d+)\]/g;

/** Põe `marks` no lugar da seleção, separados do texto em volta, e devolve onde o cursor fica. */
export function insertImageMarks(text: string, marks: string[], from: number, to = from): { text: string; caret: number } {
  const before = text.slice(0, from);
  const after = text.slice(to);
  const inserted = `${before && !/\s$/.test(before) ? " " : ""}${marks.join(" ")}${/^\s/.test(after) ? "" : " "}`;
  return { text: before + inserted + after, caret: before.length + inserted.length };
}

/** A imagem `removed` saiu: o marcador dela some e as seguintes descem um número. */
export function dropImageMark(text: string, removed: number): string {
  return text
    .replace(/\[(?:Imagem|Image) (\d+)\] ?/g, (mark, n: string) => (Number(n) === removed ? "" : mark))
    .replace(MARK, (mark, word: string, n: string) => (Number(n) > removed ? `[${word} ${Number(n) - 1}]` : mark));
}

/** `by` imagens entraram antes das que o texto cita. */
export function shiftImageMarks(text: string, by: number): string {
  return text.replace(MARK, (_, word: string, n: string) => `[${word} ${Number(n) + by}]`);
}

/** O texto sem os marcadores, para reaproveitar um pedido sem as imagens dele. */
export function stripImageMarks(text: string): string {
  return text.replace(/\[(?:Imagem|Image) \d+\] ?/g, "").trim();
}

/** O texto sem os marcadores do começo, para um título; se não sobrar nada, fica como veio. */
export function withoutLeadingMarks(text: string): string {
  return text.replace(/^(?:\s*\[(?:Imagem|Image) \d+\])+\s*/, "") || text;
}
