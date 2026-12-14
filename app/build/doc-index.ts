import { globSync, readFileSync } from "node:fs";
import { join } from "node:path";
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
  const categories: Record<string, Labels> = parse(readFileSync(join(root, "categorias.yaml"), "utf8"));
  for (const [key, labels] of Object.entries(categories)) {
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

/** Só o índice e os ícones usados entram no app. Cada página continua sob demanda. */
export function docIndex(root: string): Plugin {
  const name = "virtual:av-docs";
  return {
    name: "av-docs",
    resolveId(id) {
      if (id === name) return "\0" + name;
    },
    load(id) {
      if (id !== "\0" + name) return;
      this.addWatchFile(join(root, "categorias.yaml"));
      const { pages, categories } = readCatalog(root);
      for (const page of pages) this.addWatchFile(join(root, page.path));
      const icons = [...new Set(pages.map((p) => p.icon))].join(",");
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
      if (index) return [...modules, index];
    },
  };
}
