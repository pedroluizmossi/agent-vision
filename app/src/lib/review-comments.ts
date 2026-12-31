/** Linha de um patch com o número dela no arquivo novo (ou no antigo, se foi removida). */
export interface PatchLine {
  index: number;
  text: string;
  kind: "add" | "del" | "context" | "hunk";
  /** Número no arquivo novo; nas linhas removidas, no antigo. `null` no cabeçalho do trecho e nos avisos (`\ No newline...`). */
  line: number | null;
}

export interface ReviewComment {
  path: string;
  line: number;
  kind: PatchLine["kind"];
  code: string;
  text: string;
}

/** Linhas do patch a partir do primeiro `@@`, numeradas como no editor. */
export function patchLines(patch: string): PatchLine[] {
  const raw = patch.split("\n");
  if (raw.at(-1) === "") raw.pop();
  const start = raw.findIndex((l) => l.startsWith("@@"));
  // Só renomeado ou com outra permissão: sobra o cabeçalho do git, que não é linha de arquivo nenhum.
  if (start < 0) return raw.map((text, index) => ({ index, text, kind: "hunk", line: null }));
  let oldLine = 0;
  let newLine = 0;
  return raw.slice(start).map((text, index) => {
    const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(text);
    if (hunk) {
      oldLine = Number(hunk[1]);
      newLine = Number(hunk[2]);
      return { index, text, kind: "hunk", line: null };
    }
    if (text.startsWith("@@")) return { index, text, kind: "hunk", line: null };
    // `\ No newline at end of file`: aviso do diff, não é linha de nenhum dos arquivos.
    if (text.startsWith("\\")) return { index, text, kind: "hunk", line: null };
    if (text.startsWith("+")) return { index, text, kind: "add", line: newLine++ };
    if (text.startsWith("-")) return { index, text, kind: "del", line: oldLine++ };
    oldLine++;
    return { index, text, kind: "context", line: newLine++ };
  });
}

const sortKey = (c: ReviewComment) => `${c.path}\u0000${String(c.line).padStart(8, "0")}`;

/** Mensagem para o agent com cada comentário ligado ao arquivo, à linha e ao código. */
export function reviewMessage(comments: ReviewComment[], intro: string, removedLabel: string): string {
  const items = [...comments]
    .filter((c) => c.text.trim())
    .sort((a, b) => sortKey(a).localeCompare(sortKey(b)))
    .map((c) => {
      const where = `\`${c.path}:${c.line}\`${c.kind === "del" ? ` (${removedLabel})` : ""}`;
      const code = c.code.slice(1).trim();
      const quoted = code ? `\n  > \`${code.replace(/`/g, "'")}\`` : "";
      return `- ${where}${quoted}\n  ${c.text.trim().replace(/\n/g, "\n  ")}`;
    });
  return `${intro}\n\n${items.join("\n")}`;
}
