/** Uma linha do diff, com o prefixo do formato unificado: ` ` igual, `-` tirada, `+` posta. */
export type LineDiff = { lines: string[]; added: number; removed: number };

/** Acima disto (linhas de um lado vezes as do outro, fora o começo e o fim iguais), o meio vira troca inteira. */
const MAX_CELLS = 250_000;

// O `\n` do fim fecha a última linha, não abre outra: contra o nada, "a\n" é uma linha só, como no git.
const split = (text: string, other: string) => (text ? (other ? text : text.replace(/\n$/, "")).split("\n") : []);

/** Compara dois trechos por linha (a maior subsequência comum): o que não mudou fica como contexto. */
export function lineDiff(before: string, after: string): LineDiff {
  const old = split(before, after);
  const now = split(after, before);
  let start = 0;
  while (start < old.length && start < now.length && old[start] === now[start]) start++;
  let end = 0;
  while (end < old.length - start && end < now.length - start && old[old.length - 1 - end] === now[now.length - 1 - end]) end++;
  const a = old.slice(start, old.length - end);
  const b = now.slice(start, now.length - end);

  const middle: string[] = [];
  let i = 0;
  let j = 0;
  if (a.length > 0 && b.length > 0 && a.length * b.length <= MAX_CELLS) {
    // `common[i * width + j]`: quantas linhas `a` a partir de `i` e `b` a partir de `j` têm em comum, na ordem.
    const width = b.length + 1;
    const common = new Uint32Array((a.length + 1) * width);
    for (let y = a.length - 1; y >= 0; y--) {
      for (let x = b.length - 1; x >= 0; x--) {
        common[y * width + x] = a[y] === b[x]
          ? common[(y + 1) * width + x + 1]! + 1
          : Math.max(common[(y + 1) * width + x]!, common[y * width + x + 1]!);
      }
    }
    while (i < a.length && j < b.length) {
      if (a[i] === b[j]) {
        middle.push(` ${a[i++]}`);
        j++;
      } else if (common[(i + 1) * width + j]! >= common[i * width + j + 1]!) middle.push(`-${a[i++]}`);
      else middle.push(`+${b[j++]}`);
    }
  }
  while (i < a.length) middle.push(`-${a[i++]}`);
  while (j < b.length) middle.push(`+${b[j++]}`);

  const same = (line: string) => ` ${line}`;
  return {
    lines: [...old.slice(0, start).map(same), ...middle, ...old.slice(old.length - end).map(same)],
    added: middle.filter((line) => line.startsWith("+")).length,
    removed: middle.filter((line) => line.startsWith("-")).length,
  };
}

const text = (value: unknown) => (typeof value === "string" ? value : undefined);

// A conversa se redesenha a cada pedaço da resposta, e a entrada de uma chamada é sempre o mesmo objeto.
const known = new WeakMap<object, LineDiff>();

/** O diff de uma troca de um `Edit` (`old_string`/`new_string`) ou do Oh My Pi (`oldText`/`newText`). */
export function editDiff(edit: Record<string, unknown>): LineDiff {
  let diff = known.get(edit);
  if (!diff) {
    diff = lineDiff(text(edit.old_string) ?? text(edit.oldText) ?? "", text(edit.new_string) ?? text(edit.newText) ?? "");
    known.set(edit, diff);
  }
  return diff;
}
