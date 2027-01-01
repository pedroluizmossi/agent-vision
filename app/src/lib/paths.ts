/**
 * Caminhos do sistema que o daemon manda (`cwd` de tarefas e sessões, pasta de projetos), com a regra de
 * `av_core::paths` (`is_within`, `same`): "está dentro" por componente (`/a/bc` não fica dentro de `/a/b`)
 * e separador no fim não conta.
 *
 * Quem decide é o formato do caminho, não o sistema do navegador: com letra de unidade (`C:\`) ou
 * compartilhamento (`\\servidor`), inclusive na forma estendida (`\\?\C:\`), é do Windows, aceita `\` e
 * `/` e não diferencia maiúsculas (o NTFS não diferencia, e as CLIs gravam o `cwd` com a grafia de quem
 * as abriu). Os outros são comparados como texto com `/`, como sempre. Caminhos relativos que o app monta
 * com `/` (arquivos do projeto) não passam por aqui.
 */

/** O caminho é do Windows: letra de unidade ou `\\` no começo. */
export function isWindowsPath(path: string): boolean {
  return /^[a-zA-Z]:(?:[\\/]|$)/.test(path) || path.startsWith("\\\\");
}

/**
 * Componentes de um caminho do Windows, com a grafia original: a unidade (`c:`) ou `\\` (compartilhamento)
 * primeiro, depois as pastas. A forma estendida vira a comum.
 */
function windowsParts(path: string): string[] {
  let rest = path;
  if (/^\\\\\?\\UNC\\/i.test(rest)) rest = `\\\\${rest.slice(8)}`;
  else if (rest.startsWith("\\\\?\\")) rest = rest.slice(4);
  let head = "\\\\";
  const drive = /^([a-zA-Z]):/.exec(rest);
  if (drive) {
    head = `${drive[1].toLowerCase()}:`;
    rest = rest.slice(2);
  }
  return [head, ...rest.split(/[\\/]/).filter((part) => part !== "" && part !== ".")];
}

const lower = (parts: string[]) => parts.map((part) => part.toLowerCase());

/** Caminho do Unix sem `/` no fim (a raiz continua `/`). */
const trimUnix = (path: string) => path.replace(/\/+$/, "") || "/";

/** O caminho sem separador no fim, para mostrar ou agrupar; a raiz (`/`, `C:\`) fica como está. */
export function trimPath(path: string): string {
  if (!isWindowsPath(path)) return trimUnix(path);
  const trimmed = path.replace(/[\\/]+$/, "");
  return /^[a-zA-Z]:$/.test(trimmed) ? `${trimmed}\\` : trimmed || path;
}

/** `path` é `root` ou fica dentro dele, por componente. */
export function isWithin(path: string, root: string): boolean {
  const windows = isWindowsPath(root);
  if (windows !== isWindowsPath(path)) return false;
  if (windows) {
    const dir = lower(windowsParts(path));
    const base = lower(windowsParts(root));
    // Com `..` o texto não diz onde o caminho cai: não conta como dentro.
    if (dir.includes("..")) return false;
    return base.length <= dir.length && base.every((part, i) => part === dir[i]);
  }
  const dir = trimUnix(path);
  const base = trimUnix(root);
  return dir === base || dir.startsWith(base === "/" ? "/" : `${base}/`);
}

/** `a` e `b` são a mesma pasta pelo texto. */
export function samePath(a: string, b: string): boolean {
  return isWithin(a, b) && isWithin(b, a);
}

/** Quão funda é a pasta, para escolher a mais específica entre as que contêm um caminho. */
export function pathDepth(path: string): number {
  return isWindowsPath(path) ? windowsParts(path).length : trimUnix(path).length;
}

/** A pasta que contém `path`, com a grafia original; vazio quando só sobra a raiz. */
export function parentPath(path: string): string {
  return trimPath(path).replace(isWindowsPath(path) ? /[\\/][^\\/]*$/ : /\/[^/]*$/, "");
}

/** O último nome do caminho (a pasta ou o arquivo); a raiz, se não houver outro. */
export function basename(path: string): string {
  if (!isWindowsPath(path)) return path.split("/").filter(Boolean).pop() ?? path;
  const parts = windowsParts(path);
  return parts.length > 1 ? parts[parts.length - 1] : path;
}

/** A menor parte da pasta que separa cada caminho dos outros com o mesmo nome de arquivo; sem repetição, nada. */
export function folderHints(paths: readonly string[]): Map<string, string> {
  const groups = new Map<string, string[]>();
  for (const path of paths) groups.set(basename(path), [...(groups.get(basename(path)) ?? []), path]);
  const hints = new Map<string, string>();
  for (const same of groups.values()) {
    if (same.length < 2) continue;
    const folders = same.map((path) => pathSegments(path).segments.slice(0, -1));
    const deepest = Math.max(...folders.map((parts) => parts.length));
    let names: string[] = [];
    for (let depth = 1; depth <= Math.max(1, deepest); depth++) {
      names = folders.map((parts) => parts.slice(-depth).join("/"));
      if (new Set(names).size === same.length) break;
    }
    same.forEach((path, i) => { if (names[i]) hints.set(path, names[i]); });
  }
  return hints;
}

/**
 * O caminho de `path` a partir de `root`, com `/` (o formato dos arquivos do projeto), se ele estiver
 * dentro; senão `null`. A mesma pasta dá `""`.
 */
export function relativeTo(path: string, root: string): string | null {
  if (!isWithin(path, root)) return null;
  if (isWindowsPath(path)) return windowsParts(path).slice(windowsParts(root).length).join("/");
  const base = trimUnix(root);
  const dir = trimUnix(path);
  return dir === base ? "" : dir.slice(base === "/" ? 1 : base.length + 1);
}

/** `path` (relativo, com `/`) dentro da pasta `dir`, com o separador do formato de `dir`. */
export function joinPath(dir: string, path: string): string {
  if (!isWindowsPath(dir)) return `${dir.replace(/\/+$/, "")}/${path}`;
  return `${dir.replace(/[\\/]+$/, "")}\\${path.replace(/\//g, "\\")}`;
}

/** Os componentes do caminho, com a grafia original, para montar a árvore de pastas. */
export function pathSegments(path: string): { windows: boolean; segments: string[] } {
  const windows = isWindowsPath(path);
  return { windows, segments: windows ? windowsParts(path) : path.split("/").filter(Boolean) };
}

/** O caminho formado pelos componentes de {@link pathSegments}. */
export function joinSegments(segments: string[], windows: boolean): string {
  if (!windows) return `/${segments.join("/")}`;
  const [head = "", ...rest] = segments;
  return head === "\\\\" ? `\\\\${rest.join("\\")}` : `${head}\\${rest.join("\\")}`;
}

/** Dois componentes são a mesma pasta: no Windows, sem diferenciar maiúsculas. */
export function sameSegment(a: string, b: string, windows: boolean): boolean {
  return windows ? a.toLowerCase() === b.toLowerCase() : a === b;
}
