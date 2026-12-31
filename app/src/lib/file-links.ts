// Os links para arquivos da máquina que os agents escrevem nas respostas (`file:///C:/...`, `/pasta/a.rs:12`,
// `src/a.rs#L4`). O filtro de endereços do Markdown barra `file:` e escreve `[blocked]` ao lado do nome, e os outros
// abririam um endereço que não existe: aqui eles viram caminho e linha antes do filtro.
import { isWindowsPath, joinPath, relativeTo } from "@/lib/paths";

export interface FileLink {
  path: string;
  line?: number;
}

/** `mod.rs:12` ou `mod.rs:12-20`: parece um esquema de URL, mas é arquivo e linha. `127.0.0.1:3000` é endereço. */
const NAME_AND_LINE = /^(?!(?:\d+\.){3}\d+:)[^/\\:]+\.\w+:\d+(?::\d+)?(?:-\d+(?::\d+)?)?$/i;

/**
 * O arquivo que o endereço cita, ou `null` se ele não é um arquivo da máquina. `file://` e o caminho do Windows sempre
 * são; `/pasta/a.rs` e `src/a.rs` só com `anyPath`, na conversa de um agent (num work item, podem ser do site dele).
 */
export function fileLink(url: string, anyPath: boolean): FileLink | null {
  let raw = url;
  if (/^file:\/\//i.test(raw)) {
    raw = raw.slice("file://".length).replace(/^localhost(?=\/)/i, "");
    // `file://servidor/...` é outra máquina: fica como texto, sem caminho a abrir.
    if (!raw.startsWith("/")) return null;
  } else if (!isWindowsPath(raw)) {
    if (!anyPath || /^(?:[#?]|\/\/)/.test(raw) || raw === "") return null;
    if (/^[a-z][a-z0-9+.-]*:/i.test(raw) && !NAME_AND_LINE.test(raw)) return null;
  }
  try { raw = decodeURIComponent(raw); } catch { /* `%` solto no nome: vale como está. */ }
  const found = /(?:#L(\d+)(?:C\d+)?(?:-L?\d+(?:C\d+)?)?|:(\d+)(?::\d+)?(?:-\d+(?::\d+)?)?)$/.exec(raw);
  const line = found ? Number(found[1] ?? found[2]) : undefined;
  let path = found ? raw.slice(0, found.index) : raw;
  if (/^\/[a-z]:[\\/]/i.test(path)) path = path.slice(1);
  if (path === "" || path.endsWith("/") || path.endsWith("\\")) return null;
  return line ? { path, line } : { path };
}

/**
 * O arquivo que um trecho selecionado nomeia, ou `null`. É texto solto, sem a marcação de um link: só vale o que tem cara de
 * caminho, com pasta e extensão (`src/a.rs`) ou com a linha (`a.rs:12`), para `Node.js` e `e/ou` não virarem arquivo.
 */
export function selectedFile(text: string): FileLink | null {
  const raw = text.trim().replace(/^[`"'(<[]+/, "").replace(/[`"')>\],;.:]+$/, "");
  if (raw === "" || /\s/.test(raw)) return null;
  if (!NAME_AND_LINE.test(raw) && !/[/\\][^/\\]*\.\w+(?:(?::\d+){1,2}(?:-\d+(?::\d+)?)?)?$/.test(raw)) return null;
  return fileLink(raw, true);
}

/** O caminho a partir da primeira das pastas que contém o arquivo; o relativo parte de `base`. Fora delas, `null`. */
export function insideRoots(path: string, roots: readonly string[], base: string): string | null {
  const absolute = path.startsWith("/") || isWindowsPath(path) ? path : joinPath(base, path.replace(/^(?:\.\/)+/, ""));
  if (absolute.split(/[\\/]/).includes("..")) return null;
  for (const root of roots) {
    const relative = relativeTo(absolute, root);
    if (relative) return relative;
  }
  return null;
}
