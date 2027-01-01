// Mantém os exemplos literais. Só reescreve nós de link e comentários do AV fora de blocos de código.
import { fromMarkdown } from "mdast-util-from-markdown";
import { gfmTableFromMarkdown } from "mdast-util-gfm-table";
import { gfmTable } from "micromark-extension-gfm-table";
import { visit } from "unist-util-visit";

// No site, um exemplo estático imediatamente antes de uma interação seria exibido duas vezes.
export function siteMarkdown(body) {
  return body.replace(/^<!-- av:static -->$[\s\S]*?^<!-- \/av:static -->$/gm, (block, start) =>
    /^\s*<!-- av:interactive /.test(body.slice(start + block.length)) ? "" : block);
}

export function portableMarkdown(body, absolute) {
  const tree = fromMarkdown(body, {
    extensions: [gfmTable()],
    mdastExtensions: [gfmTableFromMarkdown()],
  });
  const edits = [];
  visit(tree, (node) => {
    const start = node.position.start.offset;
    const end = node.position.end.offset;
    const raw = body.slice(start, end);
    if (node.type === "html" && /^<!-- \/?av:[^>]*-->$/.test(raw)) {
      edits.push([start, end, ""]);
    }
    if (!["link", "image", "definition"].includes(node.type) || !node.url || /^(?:[a-z]+:|\/\/)/i.test(node.url)) return;
    const at = raw.indexOf(node.url, node.type === "definition" ? raw.indexOf("]:") + 2 : raw.lastIndexOf("](") + 2);
    if (at >= 0) edits.push([start + at, start + at + node.url.length, absolute(node.url)]);
  });
  for (const [start, end, value] of edits.sort(([a], [b]) => b - a)) {
    body = body.slice(0, start) + value + body.slice(end);
  }
  return body.trim() + "\n";
}

export function exportDocs({ pages, base, write, resolveLink, categories, menu }) {
  const summary = ["# agent-vision", "", "> Orquestrador local de agents de IA. Consulte os guias de operação antes de delegar ou integrar alterações.", ""];
  const full = [];
  const entries = [];
  for (const page of pages.values()) {
    const { meta, file, title, description, out } = page;
    const url = base + out;
    const markdown = base + "docs/" + file;
    const text = portableMarkdown(page.body, (href) => new URL(resolveLink(page, href), url).href);
    write("docs/" + file, text);
    full.push(`Fonte: <${url}>\n\n${text}`);
    const category = categories[meta.category]?.pt ?? "Repositório";
    entries.push({ id: meta.id ?? file, title, category, description, keywords: meta.keywords ?? [], url, markdown, anchors: [...page.ids] });
  }
  for (const group of menu) {
    const lines = group.sections.flatMap((s) => s.items)
      .filter(({ file }) => pages.get(file).meta.id)
      .map(({ label, file }) => `- [${label}](${base}docs/${file})`);
    if (lines.length) summary.push("## " + group.title, "", ...lines, "");
  }
  summary.push("## Optional", "", `- [Índice de todas as páginas](${base}docs/index.json)`, `- [Documentação completa](${base}llms-full.txt)`, "");
  write("llms.txt", summary.join("\n"));
  write("llms-full.txt", full.join("\n---\n\n"));
  write("docs/index.json", JSON.stringify(entries));
}
