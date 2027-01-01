import { connections, graph, vertices, views } from "@/docs/architecture/model";
import { existsSync, globSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { readCatalog, searchSections } from "../build/doc-index";
import { join, resolve } from "node:path";
import { createProcessor } from "@mdx-js/mdx";
import GithubSlugger from "github-slugger";
import { fromMarkdown } from "mdast-util-from-markdown";
import { toString } from "mdast-util-to-string";
import { visit } from "unist-util-visit";
import { expect, test } from "vitest";
import { categories, icons, pages } from "virtual:av-docs";
import { router } from "@/router";
import { TOOL_WINDOWS } from "@/lib/tool-windows";
import { docForRoute } from "@/lib/documentation";
import { docParts, withoutMetadata } from "@/lib/doc-content";
import { components } from "@/docs/blocks";

const root = resolve("../docs");
const read = (path: string) => readFileSync(join(root, path), "utf8");

test("a central cobre as rotas e janelas reais e usa ícones existentes", () => {
  for (const group of Object.values(categories)) expect(icons[group.icon]).toBeDefined();
  const routes = pages.flatMap((p) => p.routes);
  expect(routes.sort()).toEqual(Object.keys(router.routesByPath).sort());
  expect(pages.flatMap((p) => p.panels).sort()).toEqual(TOOL_WINDOWS.map((w) => w.id).sort());
  for (const page of pages) {
    expect(icons[page.icon], page.path).toBeDefined();
    for (const route of page.routes) expect(docForRoute(route.replace(/\$\w+/g, "exemplo")), route).toBe(page.id);
  }
});

test("os links locais da documentação apontam para arquivos e seções existentes", () => {
  const errors: string[] = [];
  const headings = new Map<string, Set<string>>();
  const links: { file: string; url: string }[] = [];
  for (const item of [...Object.values(vertices), ...connections]) {
    if (item.doc) links.push({ file: "mapa.json", url: item.doc });
  }
  for (const file of globSync("**/*.{md,mdx}", { cwd: root })) {
    const body = withoutMetadata(read(file));
    const tree = file.endsWith(".mdx") ? createProcessor().parse(body) : fromMarkdown(body);
    const slugger = new GithubSlugger();
    const ids = new Set<string>();
    headings.set(join(root, file), ids);
    visit(tree, (node) => {
      if (node.type === "html") {
        for (const anchor of node.value.matchAll(/<a\s+(?:name|id)=["']([^"']+)["']/gi)) ids.add(anchor[1]);
      }
      if (node.type === "heading") ids.add(slugger.slug(toString(node)));
      if (node.type === "link" || node.type === "image" || node.type === "definition") {
        if (!/^(?:[a-z]+:|\/\/)/i.test(node.url)) links.push({ file, url: node.url });
      }
    });
  }
  for (const { file, url } of links) {
    const [path, hash] = decodeURI(url).split("#");
    const target = path ? resolve(root, file, "..", path.split("?")[0]) : join(root, file);
    if (!existsSync(target) || (hash && headings.has(target) && !headings.get(target)?.has(hash))) {
      errors.push(`${file} → ${url}`);
    }
  }
  expect(errors).toEqual([]);
});

test("cada interação tem MDX, componentes conhecidos e estruturas equivalentes nos dois idiomas", () => {
  const files = new Set(globSync("*.mdx", { cwd: join(root, "interativos") }));
  const used = new Set<string>();
  const processor = createProcessor();
  for (const page of pages) {
    for (const part of docParts(read(page.path))) {
      if ("text" in part) {
        expect(part.text, page.path).not.toMatch(/^<!-- av:interactive/m);
        continue;
      }
      const names = files.has(part.block + ".mdx") ? [part.block + ".mdx"] : [part.block + ".pt.mdx", part.block + ".en.mdx"];
      const versions = names.map((name) => {
        expect(files.has(name), page.path + " → " + name).toBe(true);
        used.add(name);
        const tree = processor.parse(read("interativos/" + name));
        const structure: string[] = [];
        visit(tree, (node) => {
          if (node.type !== "mdxJsxFlowElement" && node.type !== "mdxJsxTextElement") return;
          if (!node.name || !/^[A-Z]/.test(node.name)) return;
          expect(Object.hasOwn(components, node.name), name + " → " + node.name).toBe(true);
          structure.push(node.name);
          if (node.name === "GuideCard") {
            const topic = node.attributes.find((a) => a.type === "mdxJsxAttribute" && a.name === "topic");
            if (topic?.type !== "mdxJsxAttribute" || typeof topic.value !== "string") throw Error(name);
            expect(pages.some((page) => page.id === topic.value), name + " → " + topic.value).toBe(true);
            structure.push(topic.value);
          }
          if (node.name === "Sample") {
            const source = node.attributes.find((a) => a.type === "mdxJsxAttribute" && a.name === "source");
            if (source?.type !== "mdxJsxAttribute" || typeof source.value !== "string") throw Error(name);
            expect(existsSync(resolve("..", source.value)), source.value).toBe(true);
            structure.push(source.value);
          }
        });
        return structure;
      });
      if (versions.length > 1) expect(versions[0]).toEqual(versions[1]);
    }
  }
  expect(used).toEqual(files);
});

test("um guia novo só precisa do Markdown e o índice recusa IDs repetidos ou categorias inválidas", () => {
  const dir = mkdtempSync(join(tmpdir(), "av-doc-index-"));
  try {
    writeFileSync(join(dir, "categorias.yaml"), "start: {pt: Início, en: Start, icon: Rocket}");
    const page = "---\nid: teste\ntitle_en: Test\ncategory: start\norder: 10\nroutes: [/]\n---\n# Exemplo";
    writeFileSync(join(dir, "exemplo.md"), page);
    expect(readCatalog(dir).pages).toMatchObject([{ id: "teste", pt: "Exemplo", routes: ["/"] }]);
    const other = join(dir, "outro.md");
    writeFileSync(other, page);
    expect(() => readCatalog(dir)).toThrow("id:teste repetido");
    writeFileSync(other, page.replace("category: start", "category: ausente"));
    expect(() => readCatalog(dir)).toThrow("categoria desconhecida");
    writeFileSync(other, page.replace("category: start", ""));
    expect(() => readCatalog(dir)).toThrow(".category");
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("marcadores em exemplos de código não ativam blocos e uma página pode combinar interações", () => {
  const example = "```md\n<!-- av:interactive arquitetura -->\n```";
  const content = example + "\n<!-- av:interactive arquitetura -->\ntexto\n<!-- av:interactive canais -->";
  expect(docParts(content).flatMap((part) => "block" in part ? [part.block] : [])).toEqual(["arquitetura", "canais"]);
});

test("os mapas referenciam componentes, conexões, guias e arquivos existentes", () => {
  for (const view of Object.keys(views)) {
    for (const id of graph(view).positions.keys()) expect(vertices[id], id).toBeDefined();
  }
  for (const item of [...Object.values(vertices), ...connections]) {
    if (item.source) expect(existsSync(resolve("..", item.source)), item.source).toBe(true);
    if ("view" in item && item.view) expect(views[item.view]).toBeDefined();
    if ("from" in item) {
      expect(vertices[item.from], item.id).toBeDefined();
      expect(vertices[item.to], item.id).toBeDefined();
    }
  }
});

test("a central mantém os dois diagramas originais como alternativas expansíveis", () => {
  const guide = read("conceitos/arquitetura.md");
  expect(guide).toContain("sequenceDiagram");
  const text = docParts(guide).flatMap((part) => "text" in part ? [part.text] : []).join("");
  const diagrams = docParts(guide).flatMap((part) => "text" in part && part.diagram ? [part.text] : []);
  expect(diagrams).toHaveLength(2);
  expect(diagrams[0]).toContain("flowchart LR");
  expect(diagrams[1]).toContain("sequenceDiagram");
  expect(text).not.toContain("av:diagram");
  expect(text).not.toContain("av:static");
  expect(text).toContain("## Veja também");
  const sample = "~~~md\n<!-- av:static -->\nexemplo\n<!-- /av:static -->\n~~~";
  expect(docParts(sample)).toEqual([{ text: sample }]);
});

test("a busca separa células, omite diagramas e preserva comandos", () => {
  const [section] = searchSections([
    "# Referência", "", "| Campo | Valor |", "| --- | --- |", "| Estado | **Ativo** |", "",
    "```mermaid", "graph TD", "A --> B", "```", "", "```sh", "av ps -a", "```",
  ].join("\n"));
  expect(section.text.trim()).toBe("Campo Valor Estado Ativo av ps -a");
});
