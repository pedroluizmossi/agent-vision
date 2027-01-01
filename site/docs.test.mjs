import assert from "node:assert/strict";
import { globSync, readFileSync } from "node:fs";
import { test } from "node:test";
import { parse } from "yaml";
import { renderBlocks } from "./blocks.mjs";
import { portableMarkdown, siteMarkdown } from "./exports.mjs";

const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
const index = JSON.parse(read("dist/docs/index.json"));
const short = read("dist/llms.txt");
const full = read("dist/llms-full.txt");
const local = (url) => "dist/" + new URL(url).pathname.replace(/^\/agent-vision\//, "");

test("cada página tem HTML, Markdown, âncoras e uma entrada no texto completo", () => {
  const files = globSync("**/*.md", { cwd: new URL("../docs/", import.meta.url) });
  assert.equal(index.length, files.length);
  assert.equal(new Set(index.map((entry) => entry.id)).size, files.length);
  const texts = full.split(/^Fonte: </m);
  assert.equal(texts.length, files.length + 1);
  for (const [i, entry] of index.entries()) {
    const html = read(local(entry.url));
    const md = read(local(entry.markdown));
    assert.ok(md.trim() && texts[i + 1].startsWith(entry.url + ">\n\n" + md), entry.id);
    assert.ok(html.includes('type="text/markdown"'), entry.id);
    for (const anchor of entry.anchors) assert.ok(html.includes(`id="${anchor}"`) || html.includes(`name="${anchor}"`) ||
      html.includes(`id='${anchor}'`), entry.id + "#" + anchor);
  }
});

test("o menu usa as categorias do app e llms.txt inclui cada guia uma vez", () => {
  const html = read("dist/docs/index.html");
  for (const { pt, icon } of Object.values(parse(read("../docs/categorias.yaml")))) {
    assert.ok(html.includes(`icons.svg#${icon}"/></svg>${pt}</summary>`), pt);
  }
  for (const entry of index.filter((p) => !p.id.endsWith(".md"))) {
    assert.equal(short.split("(" + entry.markdown + ")").length, 2, entry.id);
  }
});

test("a versão portátil preserva código e resolve links em parágrafos e tabelas", () => {
  const body = "# Guia\n\n[Ver](ex.md) e `[Ver](ex.md)`\n\n| Link |\n| --- |\n| [Aqui](#x) |\n\n<!-- av:interactive teste -->";
  const md = portableMarkdown(body, (href) => new URL(href, "https://example.org/p").href);
  assert.match(md, /\[Ver\]\(https:\/\/example.org\/ex.md\) e `\[Ver\]\(ex.md\)`/);
  assert.ok(md.includes("https://example.org/p#x"));
  assert.ok(!md.includes("av:interactive"));
});

test("o Chat inclui exemplos, passos, avisos e cartões mesmo sem JavaScript", () => {
  const html = read("dist/docs/guias/app/chat.html");
  for (const block of ["steps", "examples", "snippet", "callout", "expand", "cards"]) {
    assert.ok(html.includes(`class="av-${block}`), block);
  }
  for (const [, value] of read("../docs/interativos/chat-exemplos.pt.mdx").matchAll(/value="([^"]+)"/g)) {
    assert.ok(html.includes(value), value);
  }
});

test("o renderizador recusa expressões e componentes sem suporte", () => {
  for (const source of ["<Script />", "<Step>sozinho</Step>", '<Snippet label="x" value={fn()} />']) {
    assert.throws(() => renderBlocks(source, {}), /linha 1/);
  }
});

test("os roteiros de agents usam comandos e argumentos MCP das referências geradas", () => {
  const cli = read("../docs/referencia/cli.md");
  const mcp = read("../docs/referencia/mcp.md");
  const delegate = mcp.split("### `delegate`")[1].split("\n### ")[0];
  const fields = new Set([...delegate.matchAll(/^\| `(\w+)` \|/gm)].map((m) => m[1]));
  for (const file of globSync("*.md", { cwd: new URL("../docs/agents/", import.meta.url) })) {
    const source = read("../docs/agents/" + file);
    for (const [command] of source.matchAll(/\bav (?:daemon |mcp |diagnostics |connections )?[a-z][a-z-]+/g)) {
      assert.ok(cli.includes("### `" + command + "`"), file + ": " + command);
    }
    for (const [, json] of source.matchAll(/^```json\n([\s\S]*?)\n```/gm)) {
      const example = JSON.parse(json);
      if (file !== "delegacao.md") continue;
      assert.ok(example.prompt);
      for (const key of Object.keys(example)) assert.ok(fields.has(key), key);
    }
  }
});

test("o site só omite o texto alternativo imediatamente antes da interação", () => {
  const block = (text) => "<!-- av:static -->\n" + text + "\n<!-- /av:static -->";
  const body = [block("links"), "## Conteúdo", block("alternativa"), "<!-- av:interactive teste -->"].join("\n\n");
  const result = siteMarkdown(body);
  assert.ok(result.includes("links") && result.includes("## Conteúdo"));
  assert.ok(!result.includes("alternativa"));
});
