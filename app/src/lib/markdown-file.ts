// O que um arquivo Markdown tem de diferente do texto de uma conversa: os links partem da pasta dele, e ele pode ter um
// cabeçalho YAML.

type Node = { type?: string; url?: string; value?: string; identifier?: string; children?: Node[]; data?: { hName: string; hProperties: Record<string, string> } };

/** A âncora de um título, como o GitHub a escreve. */
export const anchorOf = (title: string) =>
  title.trim().toLowerCase().replace(/[^\p{L}\p{N}\p{M}_\- ]/gu, "").replaceAll(" ", "-");

/** Onde está a âncora entre as dos títulos: o GitHub põe `-1`, `-2` nos que repetem o nome de um anterior. */
export function anchorIndex(titles: readonly string[], anchor: string): number {
  const exact = titles.indexOf(anchor);
  const [, base, nth] = /^(.*)-(\d+)$/.exec(anchor) ?? [];
  if (exact >= 0 || base === undefined) return exact;
  let left = Number(nth);
  return titles.findIndex((title) => title === base && left-- === 0);
}

/** O texto a mostrar: sem a marca de ordem de bytes e com o cabeçalho YAML num bloco de código. */
export const markdownPage = (text: string) =>
  text.replace(/^\uFEFF/, "").replace(/^---[ \t]*\r?\n([\s\S]*?)\r?\n---[ \t]*(?:\r?\n|$)/, "~~~~yaml\n$1\n~~~~\n\n");

/** O caminho a partir da raiz do que `url` nomeia no arquivo `from`; `null` se é um endereço ou sai da raiz. */
export function resolveFrom(from: string, url: string): string | null {
  if (/^(?:[a-z][a-z\d+.-]*:|\/\/|#)/i.test(url)) return null;
  let path = url.replace(/[?#].*$/, "");
  try { path = decodeURIComponent(path); } catch { /* `%` solto no nome: vale como está. */ }
  const parts = path.startsWith("/") ? [] : from.split("/").slice(0, -1);
  for (const part of path.split("/")) {
    if (part === "" || part === ".") continue;
    if (part !== "..") parts.push(part);
    else if (parts.pop() === undefined) return null;
  }
  return parts.length ? parts.join("/") : null;
}

export type Callout = "note" | "tip" | "important" | "warning" | "caution";

/** Os destaques do Wiki.js (`{.is-info}` depois da citação) com o nome dos do GitHub (`> [!NOTE]`). */
const WIKI_CALLOUT: Record<string, Callout> = { info: "note", success: "tip", warning: "warning", danger: "caution" };

/** Remark: a citação marcada como destaque, à moda do GitHub ou do Wiki.js, vira a tag `av-callout`. */
export function callouts() {
  const visit = (node: Node) => {
    const children = node.children ?? [];
    children.forEach((child, index) => {
      if (child.type === "blockquote") {
        const kind = githubKind(child) ?? wikiKind(child, children[index + 1]);
        if (kind) child.data = { hName: "av-callout", hProperties: { kind } };
      }
      visit(child);
    });
  };
  return visit;
}

function githubKind(quote: Node): Callout | undefined {
  const first = quote.children?.[0];
  const text = first?.type === "paragraph" ? first.children?.[0] : undefined;
  const found = text?.type === "text" && /^\[!(note|tip|important|warning|caution)\][ \t]*(?:\n|$)/i.exec(text.value ?? "");
  if (!found) return undefined;
  text!.value = text!.value!.slice(found[0].length);
  // A marca sozinha na linha, antes de um parágrafo ou de um texto formatado.
  if (text!.value === "") first!.children!.shift();
  if (first!.children![0]?.type === "break") first!.children!.shift();
  if (!first!.children!.length) quote.children!.shift();
  return found[1]!.toLowerCase() as Callout;
}

function wikiKind(quote: Node, next: Node | undefined): Callout | undefined {
  // Sem linha em branco entre os dois, o Markdown põe a marca no fim do último texto da citação.
  let last: Node | undefined = quote;
  while (last?.children?.length) last = last.children.at(-1);
  const alone = next?.type === "paragraph" && next.children?.length === 1 ? next.children[0] : undefined;
  for (const text of [last, alone]) {
    const found = text?.type === "text" && /(?:^|\n)\{\.is-(info|success|warning|danger)\}\s*$/.exec(text.value ?? "");
    if (!found || (text === alone && found.index !== 0)) continue;
    text!.value = text!.value!.slice(0, found.index);
    return WIKI_CALLOUT[found[1]!];
  }
  return undefined;
}

/** Remark: os links relativos do arquivo `from` viram a tag `av-file` (`Content.tsx`), e as imagens, um caminho da raiz. */
export function relativeFiles(from: string) {
  const rooted = (url: string) => {
    const path = resolveFrom(from, url);
    return path === null ? url : `/${path.split("/").map(encodeURIComponent).join("/")}`;
  };
  const definitions = new Map<string, string>();
  const define = (node: Node) => {
    if (node.type === "definition" && node.identifier && node.url !== undefined && !definitions.has(node.identifier)) definitions.set(node.identifier, node.url);
    node.children?.forEach(define);
  };
  /** Os `<a>` do HTML ainda abertos, e se cada um virou `av-file`: a abertura e o fechamento podem vir em nós separados. */
  const open: boolean[] = [];
  const htmlLink = (tag: string, attributes: string | undefined) => {
    if (attributes === undefined) return open.pop() ? "</av-file>" : tag;
    const url = /(?:^|\s)href=(["'])(.*?)\1/i.exec(attributes)?.[2];
    const target = url ? linkTo(url.replaceAll("&amp;", "&")) : null;
    if (!attributes.trimEnd().endsWith("/")) open.push(!!target);
    if (!target) return tag;
    const attribute = (text: string) => text.replaceAll("&", "&amp;").replaceAll('"', "&quot;").replaceAll("<", "&lt;");
    return `<av-file path="${attribute(target.path)}"${target.line ? ` line="${target.line}"` : ""}>`;
  };
  const linkTo = (url: string) => {
    const path = url.startsWith("#") && url.length > 1 ? decoded(url) : resolveFrom(from, url);
    const line = /#L(\d+)/.exec(url)?.[1];
    return path ? { path, ...(line && !path.startsWith("#") ? { line } : {}) } : null;
  };
  const visit = (node: Node) => {
    for (const child of node.children ?? []) {
      // `[guia][g]` com `[g]: guia.md` no fim da página: daqui em diante, um link ou uma imagem como os outros.
      const defined = child.identifier !== undefined && definitions.get(child.identifier);
      if (defined && (child.type === "linkReference" || child.type === "imageReference")) {
        child.type = child.type === "linkReference" ? "link" : "image";
        child.url = defined;
      }
      if (child.type === "image" && child.url) child.url = rooted(child.url);
      else if (child.type === "html" && child.value) {
        child.value = child.value
          .replace(/(<img\b[^>]*?\ssrc=)(["'])(.*?)\2/gi, (_, start: string, quote: string, url: string) => start + quote + rooted(url) + quote)
          // O Streamdown descarta o `<a>` sem endereço, que só marca um ponto da página.
          .replace(/<a\s+(?:id|name)=(["'])([^"'<>]*)\1\s*\/?>(?:<\/a\s*>)?/gi, '<span id="$2"></span>')
          .replace(/<a\b([^>]*)>|<\/a\s*>/gi, htmlLink);
      } else if (child.type === "link" && child.url && !child.data) {
        const target = linkTo(child.url);
        if (target) child.data = { hName: "av-file", hProperties: target };
      }
      visit(child);
    }
  };
  return (tree: Node) => {
    define(tree);
    visit(tree);
  };
}

function decoded(anchor: string) {
  try { return decodeURIComponent(anchor); } catch { return anchor; }
}
