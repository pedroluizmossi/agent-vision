// Monta o site do GitHub Pages em `site/dist`. Nada daqui é cópia: a documentação sai de `docs/`, os
// personagens e as cores dos temas saem do app, e o navegador lê as novidades das releases e a Loja do catálogo publicado.
//
// O build falha se um link ou uma âncora da documentação ou das páginas não existir.
import { cpSync, existsSync, globSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, posix, resolve } from "node:path";
import GithubSlugger from "github-slugger";
import { Marked } from "marked";
import { createHighlighter } from "shiki";
import { parse as parseYaml } from "yaml";

const SITE = import.meta.dirname;
const ROOT = resolve(SITE, "..");
const DOCS = join(ROOT, "docs");
const DIST = join(SITE, "dist");
const REPO = "https://github.com/pedroluizmossi/agent-vision";
const URL_BASE = "https://pedroluizmossi.github.io/agent-vision/";
const errors = [];

const read = (...path) => readFileSync(join(...path), "utf8").replaceAll("\r\n", "\n");
const write = (path, text) => {
  mkdirSync(dirname(join(DIST, path)), { recursive: true });
  writeFileSync(join(DIST, path), text);
};
const escapeHtml = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const decode = (s) => s.replace(/&(?:#x([0-9a-f]+)|#(\d+)|(amp|lt|gt|quot));/gi, (_, hex, dec, name) =>
  name ? { amp: "&", lt: "<", gt: ">", quot: '"' }[name.toLowerCase()] : String.fromCodePoint(hex ? parseInt(hex, 16) : Number(dec)));
// As tags de dentro da linha saem sem deixar espaço (`<code>watch</code>:` é "watch:"); as de bloco separam as palavras.
const INLINE_TAG = /<\/?(?:a|abbr|b|code|del|em|i|kbd|mark|s|span|strong|sub|sup|u)(?:\s[^>]*)?>/gi;
const plain = (html) => decode(html.replace(INLINE_TAG, "").replace(/<[^>]+>/g, " ")).replace(/\s+/g, " ").trim();
const glob = (pattern, cwd) => globSync(pattern, { cwd }).map((f) => f.replaceAll("\\", "/")).sort();
const relative = (from, to) => posix.relative(posix.dirname(from), to) || posix.basename(to);

// --- Páginas da documentação ---------------------------------------------------------------------

const outputOf = (file) => {
  if (posix.basename(file) !== "README.md") return file.replace(/\.md$/, ".html");
  const index = posix.join(posix.dirname(file), "index.html");
  // `docs/diagramas` já tem um `index.html` próprio.
  return existsSync(join(DOCS, index)) ? file.replace(/\.md$/, ".html") : index;
};

const pages = new Map();
for (const file of glob("**/*.md", DOCS)) {
  const [, header, body] = /^(?:---\n([\s\S]*?)\n---\n)?([\s\S]*)$/.exec(read(DOCS, file));
  pages.set(file, { file, body, meta: header ? parseYaml(header) : {}, out: "docs/" + outputOf(file), ids: new Set(), links: [] });
}

/** Endereço de um link relativo do Markdown: outra página, um arquivo publicado junto ou o repositório. */
function resolveLink(page, href) {
  if (/^(?:[a-z]+:|\/\/)/i.test(href)) return href;
  const [path, hash] = decodeURI(href).split("#");
  const anchor = hash ? "#" + hash : "";
  if (!path) {
    page.links.push({ target: page.file, hash, href });
    return anchor;
  }
  const target = posix.normalize(posix.join("docs", posix.dirname(page.file), path));
  const doc = target.replace(/^docs\//, "");
  if (pages.has(doc)) {
    page.links.push({ target: doc, hash, href });
    return relative(page.out, pages.get(doc).out) + anchor;
  }
  if (!existsSync(join(ROOT, target))) {
    errors.push(`docs/${page.file} → ${href}`);
    return href;
  }
  if (/^docs\/(imagens\/|diagramas\/[^/]+\.html$)/.test(target)) return relative(page.out, target) + anchor;
  return `${REPO}/${statSync(join(ROOT, target)).isDirectory() ? "tree" : "blob"}/master/${target}${anchor}`;
}

const highlighter = await createHighlighter({
  themes: ["github-light", "github-dark"],
  langs: ["sh", "json", "toml", "rust", "ts", "markdown"],
});
const loaded = new Set(highlighter.getLoadedLanguages());

function markdownFor(page) {
  const slugger = new GithubSlugger();
  return new Marked({
    gfm: true,
    renderer: {
      heading({ tokens, depth }) {
        const html = this.parser.parseInline(tokens);
        const id = slugger.slug(decode(this.parser.parseInline(tokens, this.parser.textRenderer)));
        page.ids.add(id);
        if (depth === 1) return `<h1 id="${id}">${html}</h1>\n`;
        return `<h${depth} id="${id}">${html} <a class="anchor" href="#${id}" aria-label="Link para esta seção">#</a></h${depth}>\n`;
      },
      link({ href, tokens }) {
        return `<a href="${escapeHtml(resolveLink(page, href))}">${this.parser.parseInline(tokens)}</a>`;
      },
      image({ href, text }) {
        return `<img src="${escapeHtml(resolveLink(page, href))}" alt="${escapeHtml(text)}" loading="lazy">`;
      },
      code({ text, lang }) {
        if (lang === "mermaid") {
          page.mermaid = true;
          return `<pre class="mermaid">${escapeHtml(text)}</pre>\n`;
        }
        const html = highlighter.codeToHtml(text, {
          lang: loaded.has(lang) ? lang : "text",
          themes: { light: "github-light", dark: "github-dark" },
          defaultColor: false,
        });
        return `<div class="code">${html}</div>\n`;
      },
      table(token) {
        const row = (cells, tag) => `<tr>${cells.map((c) => `<${tag}>${this.parser.parseInline(c.tokens)}</${tag}>`).join("")}</tr>`;
        return `<div class="scroll" tabindex="0"><table><thead>${row(token.header, "th")}</thead><tbody>${token.rows.map((r) => row(r, "td")).join("")}</tbody></table></div>\n`;
      },
    },
  });
}

/** No site, um bloco interativo de comparação vira uma tabela com todos os exemplos. O mapa só existe no app. */
function interactive(name) {
  const file = [`${name}.pt.mdx`, `${name}.mdx`].map((f) => join(DOCS, "interativos", f)).find(existsSync);
  if (!file) {
    errors.push(`bloco interativo sem arquivo: ${name}`);
    return "";
  }
  const source = read(file);
  if (/<Architecture\b/.test(source)) return `<p class="only-app">O mapa interativo desta seção está na documentação dentro do app, no ícone de livro.</p>`;
  return [...source.matchAll(/<Compare title="([^"]+)" columns=\{(\[.*?\])\}[^>]*>([\s\S]*?)<\/Compare>/g)]
    .map(([, title, columns, samples]) => {
      const rows = [...samples.matchAll(/<Sample label="([^"]+)" source="([^"]+)" values=\{(\[.*?\])\}>([\s\S]*?)<\/Sample>/g)]
        .map(([, label, source, values, text]) =>
          `<tr><th><a href="${REPO}/blob/master/${source}">${escapeHtml(label)}</a></th>${JSON.parse(values).map((v) => `<td>${escapeHtml(v)}</td>`).join("")}<td>${escapeHtml(text.trim().replace(/\s+/g, " "))}</td></tr>`);
      if (!rows.length) errors.push(`comparação vazia em ${name}`);
      return `<div class="scroll" tabindex="0"><table><caption>${escapeHtml(title)}</caption><thead><tr><th>Exemplo</th>${JSON.parse(columns).map((c) => `<th>${escapeHtml(c)}</th>`).join("")}<th>O que acontece</th></tr></thead><tbody>${rows.join("")}</tbody></table></div>`;
    })
    .join("\n");
}

for (const page of pages.values()) {
  page.html = markdownFor(page)
    .parse(page.body)
    .replace(/<!-- av:interactive ([a-z0-9-]+) -->/g, (_, name) => interactive(name))
    .replace(/<!-- \/?av:[a-z]+ -->\n?/g, "");
  for (const [, id] of page.body.matchAll(/<a\s+(?:name|id)=["']([^"']+)["']/gi)) page.ids.add(id);
  page.title = plain(/<h1[^>]*>([\s\S]*?)<\/h1>/.exec(page.html)?.[1] ?? "");
  if (!page.title) errors.push(`docs/${page.file} sem título #`);
  page.description = plain(/<p>([\s\S]*?)<\/p>/.exec(page.html)?.[1] ?? page.title);
  if (page.description.length > 158) page.description = page.description.slice(0, 156).replace(/\s+\S*$/, "") + "…";
}
for (const page of pages.values()) {
  for (const { target, hash, href } of page.links) {
    if (hash && !pages.get(target).ids.has(hash)) errors.push(`docs/${page.file} → ${href} (âncora inexistente)`);
  }
}

// --- Menu: a ordem e os nomes vêm do índice `docs/README.md` -------------------------------------

/** Os guias do app são muitos para uma lista só: seguem as categorias, a ordem e os nomes curtos da central do app. */
function byCategory(section) {
  const isAppGuide = (item) => item.file.startsWith("guias/app/");
  if (!section.items.length || !section.items.every(isAppGuide)) return [section];
  const categories = parseYaml(read(DOCS, "categorias.yaml"));
  return Object.entries(categories).map(([id, labels]) => ({
    title: labels.pt,
    items: section.items
      .map((item) => ({ ...item, page: pages.get(item.file) }))
      .filter(({ page }) => page.meta.category === id)
      .sort((a, b) => a.page.meta.order - b.page.meta.order)
      .map(({ file, page }) => ({ file, label: page.meta.title ?? page.title })),
  }));
}

function readMenu() {
  const menu = [];
  const seen = new Set(["README.md"]);
  const probe = { file: "README.md", out: "docs/index.html", links: [] };
  const lexer = new Marked({ gfm: true });
  let group, section;
  for (const token of lexer.lexer(pages.get("README.md").body)) {
    if (token.type === "heading" && token.depth === 2) menu.push((group = { title: token.text, sections: [] })), (section = null);
    if (token.type === "heading" && token.depth === 3) group.sections.push((section = { title: token.text, items: [] }));
    if (token.type !== "list" || !group) continue;
    if (!section) group.sections.push((section = { title: "", items: [] }));
    lexer.walkTokens([token], (t) => {
      if (t.type !== "link") return;
      const file = posix.normalize(t.href.split("#")[0]);
      if (!pages.has(file) || seen.has(file)) return;
      seen.add(file);
      section.items.push({ file, label: plain(lexer.parseInline(t.text)) });
    });
  }
  // Uma página que o índice não cita entra no fim da seção que já tem mais páginas da mesma pasta.
  const sections = menu.flatMap((g) => g.sections);
  for (const page of pages.values()) {
    const folder = posix.dirname(page.file);
    if (seen.has(page.file) || folder === "contribuir/decisoes") continue;
    const siblings = (s) => s.items.filter((i) => posix.dirname(i.file) === folder).length;
    const home = sections.reduce((best, s) => (siblings(s) > siblings(best) ? s : best));
    const parent = siblings(home) ? home : menu.find((g) => g.title === "Diagramas" && folder === "diagramas")?.sections[0];
    if (parent) parent.items.push({ file: page.file, label: page.title });
    else errors.push(`docs/${page.file} não aparece no índice docs/README.md`);
  }
  return menu.map((g) => ({ ...g, sections: g.sections.flatMap(byCategory).filter((s) => s.items.length) })).filter((g) => g.sections.length);
}
const menu = readMenu();
const order = [{ file: "README.md", label: "Início" }, ...menu.flatMap((g) => g.sections.flatMap((s) => s.items))];
const groupOf = (file) => menu.find((g) => g.sections.some((s) => s.items.some((i) => i.file === file)));
const DECISIONS = "contribuir/decisoes/README.md";
const FACES = { Começar: "rocket", Guias: "compass", Referência: "book", Conceitos: "bulb", Diagramas: "planet", Contribuir: "gear" };

function sidebar(page) {
  // As decisões são muitas para o menu: ficam no índice delas, que segue marcado.
  const current = page.file.startsWith("contribuir/decisoes/") ? DECISIONS : page.file;
  const link = ({ file, label }) =>
    `<li><a href="${relative(page.out, pages.get(file).out)}"${file === page.file ? ' aria-current="page"' : file === current ? ' class="on"' : ""}>${escapeHtml(label)}</a></li>`;
  const has = (section) => section.items.some((i) => i.file === current);
  const list = (section) => `<ul>${section.items.map(link).join("")}</ul>`;
  // Só o caminho até a página atual vem aberto. O `name` fecha o grupo vizinho quando outro abre.
  const section = (s) => (s.title ? `<details class="sub" name="secao"${has(s) ? " open" : ""}><summary>${escapeHtml(s.title)}</summary>${list(s)}</details>` : list(s));
  const group = (g) => {
    const face = relative(page.out, `bots/${FACES[g.title] ?? "owl"}.svg`);
    return `<details class="group" name="grupo"${g.sections.some(has) ? " open" : ""}><summary><img src="${face}" alt="" width="28" height="28">${escapeHtml(g.title)}</summary><div>${g.sections.map(section).join("")}</div></details>`;
  };
  return `<ul class="home">${link(order[0])}</ul>${menu.map(group).join("")}`;
}

// --- Saída ---------------------------------------------------------------------------------------

const head = ({ path, title, description }) => `<meta name="description" content="${escapeHtml(description)}">
<link rel="canonical" href="${URL_BASE}${path.replace(/(^|\/)index\.html$/, "$1")}">
<meta property="og:type" content="website">
<meta property="og:locale" content="pt_BR">
<meta property="og:url" content="${URL_BASE}${path.replace(/(^|\/)index\.html$/, "$1")}">
<meta property="og:title" content="${escapeHtml(title)}">
<meta property="og:description" content="${escapeHtml(description)}">
<meta property="og:image" content="${URL_BASE}capa.jpg">
<meta name="twitter:card" content="summary_large_image">`;
const fill = (template, values) => template.replace(/\{\{(\w+)\}\}/g, (all, key) => {
  if (!(key in values)) throw new Error(`marca sem valor no modelo: ${all}`);
  return values[key];
});

/** Cores dos temas, tiradas do CSS do app: um par (claro, escuro) por tema. */
function themes() {
  const css = read(ROOT, "app/src/index.css");
  const names = { tokyonight: "Tokyo Night", catppuccin: "Catppuccin", gruvbox: "Gruvbox", nord: "Nord", rosepine: "Rosé Pine", everforest: "Everforest", kanagawa: "Kanagawa", graphite: "Grafite", indigo: "Indigo", slate: "Ardósia", sand: "Areia", olive: "Oliva", orchid: "Orquídea", clay: "Argila", dusk: "Crepúsculo", anime: "Anime" };
  const tokens = ["--ui-background", "--ui-foreground", "--ui-muted", "--ui-muted-foreground", "--ui-border", "--av-surface", "--av-preset-primary", "--av-preset-primary-foreground"];
  const declarations = (text) => Object.fromEntries([...text.matchAll(/(--[\w-]+):\s*([^;]+);/g)].map((m) => [m[1], m[2]]));
  const everywhere = declarations(css);
  return Object.fromEntries(Object.entries(names).map(([id, name]) => {
    const block = css.match(new RegExp(`:root\\[data-av-preset="${id}"\\],\\s*\\[data-av-preview="${id}"\\] \\{([\\s\\S]*?)\\n\\}`));
    if (!block) throw new Error(`tema ${id} não está mais em app/src/index.css`);
    const own = declarations(block[1]);
    const color = (token, mode) => {
      const value = own[token] ?? everywhere[token];
      const alias = /^var\((--[\w-]+)\)/.exec(value);
      if (alias) return color(alias[1], mode);
      const pair = /^light-dark\(\s*(oklch\([^)]*\)),\s*(oklch\([^)]*\))\s*\)/.exec(value);
      const found = pair ? pair[mode + 1] : value;
      if (!/^oklch\([^)]*\)$/.test(found ?? "")) throw new Error(`cor inesperada em ${id} ${token}: ${found}`);
      return found;
    };
    return [id, { name, c: [0, 1].map((mode) => tokens.map((t) => color(t, mode))) }];
  }));
}

/** Quantos temas vêm com o app. */
function themeCount() {
  const list = /export const PRESETS = \[([^\]]+)\]/.exec(read(ROOT, "app/src/lib/user-settings.ts"));
  if (!list) throw new Error("a lista PRESETS não está mais em app/src/lib/user-settings.ts");
  return String(list[1].match(/"[^"]+"/g).length);
}

rmSync(DIST, { recursive: true, force: true });
cpSync(join(SITE, "public"), DIST, { recursive: true });
for (const file of ["releases.js", "store.js", "store.css", "docs.js", "docs.css"]) write(file, read(SITE, "pages", file));
for (const file of glob("*.svg", join(ROOT, "app/src/assets/avatars"))) {
  // No site o personagem fica solto: sai o fundo que o app pinta com a cor do tema.
  write(`bots/${file}`, read(ROOT, "app/src/assets/avatars", file).replace(/\s*<rect width="64" height="64" fill="currentColor"\/>/, ""));
}
for (const file of ["claude.svg", "codex.svg", "omp.png", "agy.png"]) cpSync(join(ROOT, "app/src/assets/agents", file), join(DIST, file));
const LIBS = { "marked.js": "marked/lib/marked.umd.js", "purify.js": "dompurify/dist/purify.min.js", "mermaid.js": "mermaid/dist/mermaid.min.js" };
for (const [name, path] of Object.entries(LIBS)) cpSync(join(SITE, "node_modules", path), join(DIST, "lib", name));

write("index.html", fill(read(SITE, "pages/index.html"), {
  themes: JSON.stringify(themes()),
  themeCount: themeCount(),
  head: head({ path: "index.html", title: "agent-vision", description: "Mande o trabalho para o Claude Code, o Codex, o Oh My Pi e o Antigravity por um lugar só, veja ao vivo o que cada um faz e revise antes de aceitar." }),
}));
write("loja.html", fill(read(SITE, "pages/loja.html"), {
  head: head({ path: "loja.html", title: "Loja do agent-vision", description: "Temas, mascotes, plugins, servidores MCP, skills, presets e workflows para instalar no agent-vision com um clique." }),
}));
write("novidades.html", fill(read(SITE, "pages/novidades.html"), {
  head: head({ path: "novidades.html", title: "Novidades do agent-vision", description: "O que mudou em cada versão do agent-vision, com destaques, correções e avisos de atualização." }),
}));

const template = read(SITE, "pages/docs.html");
const index = [];
for (const page of pages.values()) {
  const root = relative(page.out, "x").slice(0, -1);
  const at = order.findIndex((i) => i.file === page.file);
  const near = (item, cls, word) => (item ? `<a class="${cls}" href="${relative(page.out, pages.get(item.file).out)}"><small>${word}</small>${escapeHtml(item.label)}</a>` : "");
  const toc = [...page.html.matchAll(/<h([23]) id="([^"]+)">([\s\S]*?) <a class="anchor"/g)];
  const group = groupOf(page.file)?.title ?? (page.file.startsWith("contribuir/") ? "Decisões de arquitetura" : "");
  write(page.out, fill(template, {
    root,
    title: escapeHtml(page.title),
    head: head({ path: page.out, title: `${page.title} · agent-vision`, description: page.description }),
    sidebar: sidebar(page),
    group: escapeHtml(group),
    content: page.html,
    toc: toc.length > 1 ? `<h2>Nesta página</h2><ul>${toc.map(([, d, id, html]) => `<li class="d${d}"><a href="#${id}">${escapeHtml(plain(html))}</a></li>`).join("")}</ul>` : "",
    near: at < 0 ? `<a class="prev" href="index.html"><small>Voltar</small>Todas as decisões</a>` : near(order[at - 1], "prev", "Anterior") + near(order[at + 1], "next", "Próxima"),
    edit: `${REPO}/blob/master/docs/${page.file}`,
    mermaid: page.mermaid ? `<script src="${root}lib/mermaid.js"></script>` : "",
  }));
  // Índice da busca: a página partida nas seções.
  const [intro, ...parts] = page.html.split(/(?=<h[23] id=")/);
  const clean = (html) => plain(html.replace(/<h[1-3][\s\S]*?<\/h[1-3]>/, "").replace(/<pre class="mermaid">[\s\S]*?<\/pre>/g, ""));
  index.push({
    p: page.out.slice(5), t: page.title, g: group,
    s: [["", "", clean(intro)], ...parts.map((h) => {
      const [, id, title] = /<h[23] id="([^"]+)">([\s\S]*?) <a class="anchor"/.exec(h);
      return [id, plain(title), clean(h)];
    })],
  });
}
write("docs/busca.json", JSON.stringify(index));

cpSync(join(DOCS, "imagens"), join(DIST, "docs/imagens"), { recursive: true });
for (const file of glob("diagramas/*.html", DOCS)) {
  const probe = { file, out: "docs/" + file, links: [] };
  write("docs/" + file, read(DOCS, file).replace(/href="([^":]+\.md)"/g, (_, href) => `href="${resolveLink(probe, href)}"`));
}

const published = glob("**/*.html", DIST);
write("sitemap.xml", `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${published.map((p) => `  <url><loc>${URL_BASE}${p.replace(/(^|\/)index\.html$/, "$1")}</loc></url>`).join("\n")}\n</urlset>\n`);

// Todo caminho local escrito nas páginas precisa existir na saída.
for (const file of published.filter((f) => !f.startsWith("docs/diagramas/") || f.endsWith("README.html"))) {
  const html = read(DIST, file).replace(/<script>[\s\S]*?<\/script[^>]*>/gi, "");
  for (const [, href] of html.matchAll(/\s(?:href|src|poster)="([^"]+)"/g)) {
    if (/^(?:[a-z]+:|\/\/|#)/i.test(href)) continue;
    const target = posix.normalize(posix.join(posix.dirname(file), decodeURI(decode(href)).split("#")[0]));
    if (!existsSync(join(DIST, target))) errors.push(`${file} → ${href} (arquivo inexistente na saída)`);
  }
}

if (errors.length) {
  console.error(`O site tem ${errors.length} problema(s):\n` + [...new Set(errors)].map((e) => "- " + e).join("\n"));
  process.exit(1);
}
console.log(`Site montado em site/dist: ${pages.size} páginas de documentação.`);
