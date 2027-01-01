import { globSync, readFileSync } from "node:fs";
import { join } from "node:path";
import GithubSlugger from "github-slugger";
import { fromMarkdown } from "mdast-util-from-markdown";
import { gfmTableFromMarkdown } from "mdast-util-gfm-table";
import { gfmTable } from "micromark-extension-gfm-table";
import { toString } from "mdast-util-to-string";
import { docParts, withoutMetadata } from "../src/lib/doc-content.ts";
import { parse } from "yaml";
import type { Plugin } from "vite";

type Labels = { pt: string; en: string };
export type DocMeta = Labels & {
  id: string;
  path: string;
  category: string;
  order: number;
  icon: string;
  keywords: string[];
  routes: string[];
  panels: string[];
};

function required(value: unknown, field: string): string {
  if (typeof value !== "string" || !value.trim()) throw new Error(`Falta texto em ${field}`);
  return value.trim();
}

function list(value: unknown, field: string): string[] {
  if (value === undefined) return [];
  if (!Array.isArray(value)) throw new Error(`${field} deve ser uma lista`);
  return value.map((item) => required(item, field));
}

export function readCatalog(root: string) {
  const categories: Record<string, Labels & { icon: string }> = parse(readFileSync(join(root, "categorias.yaml"), "utf8"));
  for (const [key, labels] of Object.entries(categories)) {
    if (!/^[A-Z][A-Za-z0-9]*$/.test(required(labels.icon, key + ".icon"))) throw new Error("Ícone inválido em " + key);
    required(labels.pt, key + ".pt");
    required(labels.en, key + ".en");
  }
  const pages: DocMeta[] = [];
  const seen = new Map<string, string>();
  for (const file of globSync("**/*.md", { cwd: root })) {
    const path = file.replaceAll("\\", "/");
    const text = readFileSync(join(root, file), "utf8");
    if (!/^---\r?\n/.test(text)) {
      if (path.startsWith("guias/app/")) throw new Error(`${path} sem metadados da central`);
      continue;
    }
    const match = /^---\r?\n([\s\S]*?)\r?\n---\r?\n/.exec(text);
    if (!match) throw new Error(`${path} tem cabeçalho YAML incompleto`);
    const data = parse(match[1]);
    const id = required(data?.id, path + ".id");
    const category = required(data.category, path + ".category");
    if (!Object.hasOwn(categories, category)) throw new Error(`${path} tem categoria desconhecida: ${category}`);
    if (!/^[a-z0-9-]+$/.test(id) || !Number.isInteger(data.order)) throw new Error(`id ou order inválido em ${path}`);
    const title = required(text.slice(match[0].length).match(/^# (.+)$/m)?.[1], path + " (# título)");
    const icon = required(data.icon ?? "BookOpen", path + ".icon");
    if (!/^[A-Z][A-Za-z0-9]*$/.test(icon)) throw new Error(`Ícone inválido em ${path}`);
    const page = {
      id, path, category, icon, order: data.order as number,
      pt: required(data.title ?? title, path + ".title"), en: required(data.title_en, path + ".title_en"),
      routes: list(data.routes, path + ".routes"), panels: list(data.panels, path + ".panels"),
      keywords: list(data.keywords, path + ".keywords"),
    };
    for (const key of [`id:${id}`, ...page.panels.map((p) => "panel:" + p), ...page.routes.map((r) => "route:" + r)]) {
      if (seen.has(key)) throw new Error(`${key} repetido em ${path} e ${seen.get(key)}`);
      seen.set(key, path);
    }
    pages.push(page);
  }
  pages.sort((a, b) => a.order - b.order || a.id.localeCompare(b.id));
  if (!seen.has("route:/")) throw new Error("Falta o guia da tela inicial (/)");
  return { categories, pages };
}

export function searchSections(raw: string) {
  const slugger = new GithubSlugger();
  const sections: { heading: string; hash: string; text: string }[] = [];
  for (const part of docParts(withoutMetadata(raw))) {
    if ("block" in part || part.diagram) continue;
    const tree = fromMarkdown(part.text, {
      extensions: [gfmTable()],
      mdastExtensions: [gfmTableFromMarkdown()],
    });
    for (const node of tree.children) {
      if (node.type === "code" && node.lang?.toLowerCase() === "mermaid") continue;
      if (node.type === "heading") {
        const heading = toString(node);
        const hash = slugger.slug(heading);
        sections.push({ heading, hash: node.depth === 1 ? "" : hash, text: "" });
      } else if (node.type !== "html" && sections.length) {
        const text = node.type === "table"
          ? node.children.flatMap((row) => row.children.map((cell) => toString(cell))).join(" ")
          : "children" in node ? node.children.map((child) => toString(child)).join(" ") : toString(node);
        sections.at(-1)!.text += text.replace(/\s+/g, " ") + " ";
      }
    }
  }
  return sections;
}

/** Só o índice e os ícones usados entram no app. Cada página continua sob demanda. */
export function docIndex(root: string): Plugin {
  const name = "virtual:av-docs";
  const search = "virtual:av-doc-search";
  return {
    name: "av-docs",
    resolveId(id) {
      if (id === name || id === search) return "\0" + id;
    },
    load(id) {
      if (id !== "\0" + name && id !== "\0" + search) return;
      this.addWatchFile(join(root, "categorias.yaml"));
      const { pages, categories } = readCatalog(root);
      for (const page of pages) this.addWatchFile(join(root, page.path));
      if (id === "\0" + search) {
        const sections = Object.fromEntries(pages.map(({ id, path }) =>
          [id, searchSections(readFileSync(join(root, path), "utf8"))]));
        return `export default ${JSON.stringify(sections)};`;
      }
      const icons = [...new Set([...pages, ...Object.values(categories)].map((p) => p.icon))].join(",");
      return `import { ${icons} } from "lucide-react";
        export const icons = { ${icons} };
        export const pages = ${JSON.stringify(pages)};
        export const categories = ${JSON.stringify(categories)};`;
    },
    configureServer(server) {
      // A pasta irmã de app/ também precisa avisar quando uma página nasce ou é removida.
      server.watcher.add(root);
    },
    hotUpdate({ file, modules }) {
      if (!file.startsWith(root.replaceAll("\\", "/") + "/") || !/\.(md|yaml)$/.test(file)) return;
      const index = this.environment.moduleGraph.getModuleById("\0" + name);
      const content = this.environment.moduleGraph.getModuleById("\0" + search);
      if (index) return [...modules, index, ...(content ? [content] : [])];
    },
  };
}
