/** Ordena caminhos pela busca: nome do arquivo começa com o texto, nome contém, caminho contém,
 * letras na ordem. Sem texto, os mais rasos primeiro. */
export function rankFiles(files: string[], query: string, limit = 50): string[] {
  const q = query.trim().toLowerCase();
  if (!q) return [...files].sort((a, b) => depth(a) - depth(b) || a.localeCompare(b)).slice(0, limit);
  const scored: [number, string][] = [];
  for (const path of files) {
    const lower = path.toLowerCase();
    const name = lower.slice(lower.lastIndexOf("/") + 1);
    let score = 0;
    if (name.startsWith(q)) score = 400;
    else if (name.includes(q)) score = 300;
    else if (lower.includes(q)) score = 200;
    else if (subsequence(lower, q)) score = 100;
    if (score) scored.push([score - Math.min(depth(path), 50) - path.length / 1000, path]);
  }
  return scored.sort((a, b) => b[0] - a[0] || a[1].localeCompare(b[1])).slice(0, limit).map(([, p]) => p);
}

const depth = (path: string) => path.split("/").length - 1;

function subsequence(text: string, query: string): boolean {
  let i = 0;
  for (const ch of text) if (ch === query[i] && ++i === query.length) return true;
  return false;
}

/** `@` digitado no começo ou depois de espaço abre o seletor; devolve a posição dele. */
export function typedMention(before: string, after: string): number | null {
  if (after.length !== before.length + 1) return null;
  let i = 0;
  while (i < before.length && before[i] === after[i]) i++;
  if (after[i] !== "@") return null;
  if (after.slice(i + 1) !== before.slice(i)) return null;
  return i === 0 || /\s/.test(after[i - 1]) ? i : null;
}

/** Troca o `@` em `at` (ou insere em `caret`) pela referência `@caminho `. */
export function insertReference(text: string, path: string, at: { mention: number } | { caret: number }): { text: string; caret: number } {
  const ref = `@${path} `;
  if ("mention" in at) {
    const next = text.slice(0, at.mention) + ref + text.slice(at.mention + 1);
    return { text: next, caret: at.mention + ref.length };
  }
  const caret = Math.max(0, Math.min(at.caret, text.length));
  const pad = caret > 0 && !/\s/.test(text[caret - 1]) ? " " : "";
  const next = text.slice(0, caret) + pad + ref + text.slice(caret);
  return { text: next, caret: caret + pad.length + ref.length };
}
