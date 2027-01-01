// Desenha no site os blocos MDX dos guias, os mesmos de `app/src/docs/GuideBlocks.tsx` e os cartões de `blocks.tsx`.
//
// O MDX nunca é executado: só entram os componentes de COMPONENTS, com atributos de texto. Qualquer outra
// coisa (componente, atributo, expressão ou Markdown de bloco) interrompe o build com a linha do erro.
// Sem JavaScript, todos os exemplos aparecem em sequência; `public/blocks.js` cria as abas e o botão de copiar.
import { ArrowRight, CircleCheck, Info, Lightbulb, OctagonAlert, TriangleAlert } from "lucide-static";

const TONES = { tip: Lightbulb, info: Info, warning: TriangleAlert, danger: OctagonAlert, success: CircleCheck };
const COMPONENTS = {
  Steps: { only: "Step" },
  Step: { parent: "Steps" },
  Examples: { needs: ["label"], only: "Example" },
  Example: { needs: ["label"], parent: "Examples" },
  Snippet: { needs: ["label", "value"], optional: ["language"], empty: true },
  Callout: { needs: ["tone", "label"] },
  Expand: { needs: ["label"] },
  GuideCards: { only: "GuideCard" },
  GuideCard: { needs: ["topic"], parent: "GuideCards", textOnly: true },
};
// Trecho de código, tag ou chave: o que estiver entre crases é texto, e uma chave fora de atributo é expressão.
const TOKEN = /(`+)(?!`)[\s\S]*?[^`]\1(?!`)|<(\/?)([A-Za-z][\w.]*)((?:\s+[\w-]+(?:=(?:"[^"]*"|'[^']*'|\{\s*"(?:[^"\\\n]|\\.)*"\s*\}))?)*)\s*(\/?)>|[<{}]/g;
const ATTRIBUTE = /([\w-]+)(?:=(?:"([^"]*)"|'([^']*)'|\{\s*("(?:[^"\\\n]|\\.)*")\s*\}))?/g;
const BLOCK_MARKDOWN = /^\s*(?:#{1,6}\s|[-*+]\s|\d+[.)]\s|>|\||`{3}|~~~|(?:import|export)\s|(?:[-*_]\s*){3,}$)/m;
const ENTITIES = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", nbsp: "\u00a0" };

const decode = (text) => text.replace(/&(?:#x([0-9a-f]+)|#(\d+)|(amp|lt|gt|quot|apos|nbsp));/gi, (_, hex, dec, name) =>
  name ? ENTITIES[name.toLowerCase()] : String.fromCodePoint(hex ? parseInt(hex, 16) : Number(dec)));

function parse(source) {
  const fail = (at, message) => { throw new Error(`linha ${source.slice(0, at).split("\n").length}: ${message}`); };
  const root = { name: "", attrs: {}, children: [] };
  const stack = [root];
  let text = "", textAt = 0;
  const flush = () => {
    const parent = stack.at(-1);
    if (text.trim()) {
      if (COMPONENTS[parent.name]?.only) fail(textAt, `<${parent.name}> só aceita <${COMPONENTS[parent.name].only}>`);
      if (BLOCK_MARKDOWN.test(text)) fail(textAt, "só parágrafos com formatação de linha são aceitos aqui; use os componentes ou o Markdown da página");
      parent.children.push(text);
    }
    text = "";
  };
  const add = (piece, at) => {
    if (!text.trim()) textAt = at + piece.search(/\S|$/);
    text += piece;
  };
  let from = 0;
  for (const match of source.matchAll(TOKEN)) {
    const [all, ticks, closing, name, rawAttrs, selfClosing] = match;
    const at = match.index;
    add(source.slice(from, at), from);
    from = at + all.length;
    if (ticks) { add(all, at); continue; }
    if (!name) fail(at, `"${all}" solto: expressões, tags incompletas e atributos que não são texto não são aceitos`);
    flush();
    const spec = Object.hasOwn(COMPONENTS, name) ? COMPONENTS[name] : fail(at, `componente não suportado no site: <${name}>`);
    const parent = stack.at(-1);
    if (closing) {
      if (parent.name !== name || rawAttrs.trim() || selfClosing) fail(at, `</${name}> não fecha <${parent.name || "nada"}>`);
      if (!spec.empty && !parent.children.length) fail(at, `<${name}> vazio`);
      stack.pop();
      continue;
    }
    const rule = COMPONENTS[parent.name];
    if (rule?.only && rule.only !== name) fail(at, `<${parent.name}> só aceita <${rule.only}>`);
    if (rule?.textOnly || rule?.empty) fail(at, `<${parent.name}> não aceita outros componentes`);
    if (spec.parent && spec.parent !== parent.name) fail(at, `<${name}> precisa ficar direto em <${spec.parent}>`);
    const attrs = {};
    for (const [, key, double, single, json] of rawAttrs.matchAll(ATTRIBUTE)) {
      if (![...(spec.needs ?? []), ...(spec.optional ?? [])].includes(key)) fail(at, `atributo não suportado em <${name}>: ${key}`);
      if (Object.hasOwn(attrs, key)) fail(at, `atributo repetido em <${name}>: ${key}`);
      if (json) try { attrs[key] = JSON.parse(json); } catch { fail(at, `texto inválido em ${key}`); }
      else attrs[key] = decode(double ?? single ?? "");
    }
    for (const key of spec.needs ?? []) if (!attrs[key]?.trim()) fail(at, `<${name}> sem ${key}`);
    if (name === "Callout" && !Object.hasOwn(TONES, attrs.tone)) fail(at, `tom desconhecido em <Callout>: ${attrs.tone}`);
    if (name === "Example" && parent.children.some((other) => other.attrs.label === attrs.label)) fail(at, `exemplo repetido: ${attrs.label}`);
    if (spec.empty && !selfClosing) fail(at, `<${name}> precisa fechar em si mesmo: <${name} … />`);
    if (!spec.empty && selfClosing) fail(at, `<${name}> vazio`);
    const node = { name, attrs, children: [], at };
    parent.children.push(node);
    if (!selfClosing) stack.push(node);
  }
  add(source.slice(from), from);
  flush();
  if (stack.length > 1) fail(stack.at(-1).at, `<${stack.at(-1).name}> não foi fechado`);
  return { nodes: root.children, fail };
}

/**
 * HTML dos blocos de um arquivo MDX.
 * `guide(topic)` devolve { title, href, icon }; `markdown(text)`, o HTML seguro de um parágrafo; `escapeHtml(text)`, o texto escapado.
 */
export function renderBlocks(source, { guide, markdown, escapeHtml }) {
  const { nodes, fail } = parse(source);
  const icon = (svg) => `<span class="av-icon" aria-hidden="true">${svg.replace(/<!--[\s\S]*?-->/g, "").trim()}</span>`;
  const paragraphs = (text) => text.trim().split(/\n[ \t]*\n/).map((p) => markdown(p.trim().replace(/\s*\n\s*/g, " ")));
  const all = (children) => children.map(render).join("");
  // Texto de um parágrafo só fica sem `<p>`, como no MDX de uma linha.
  const inline = (children) => (children.length === 1 && typeof children[0] === "string" && paragraphs(children[0]).length === 1 ? paragraphs(children[0])[0] : all(children));
  const html = {
    Steps: ({ children }) => `<ol class="av-steps">${all(children)}</ol>`,
    Step: ({ children }) => `<li>${inline(children)}</li>`,
    Examples: ({ attrs, children }) => `<div class="av-examples" role="group" aria-label="${escapeHtml(attrs.label)}">${all(children)}</div>`,
    Example: ({ attrs, children }) => `<div class="av-example" data-label="${escapeHtml(attrs.label)}"><p class="av-example-title">${escapeHtml(attrs.label)}</p>${all(children)}</div>`,
    Snippet: ({ attrs }) => `<figure class="av-snippet"><figcaption>${escapeHtml(attrs.label)}</figcaption><pre><code${attrs.language ? ` class="language-${escapeHtml(attrs.language)}"` : ""}>${escapeHtml(attrs.value)}</code></pre></figure>`,
    Callout: ({ attrs, children }) => `<aside class="av-callout av-${attrs.tone}" aria-label="${escapeHtml(attrs.label)}"><strong class="av-callout-title">${icon(TONES[attrs.tone])}${escapeHtml(attrs.label)}</strong><div>${all(children)}</div></aside>`,
    Expand: ({ attrs, children }) => `<details class="av-expand"><summary>${escapeHtml(attrs.label)}</summary><div>${all(children)}</div></details>`,
    GuideCards: ({ children }) => `<ul class="av-cards">${all(children)}</ul>`,
    GuideCard: ({ attrs, children, at }) => {
      const page = guide(attrs.topic);
      if (!page) fail(at, `guia desconhecido em <GuideCard>: ${attrs.topic}`);
      const text = children.flatMap(paragraphs).join(" ");
      if (/<a[\s>]/i.test(text)) fail(at, "<GuideCard> já é um link e não aceita outro no texto");
      return `<li><a href="${escapeHtml(page.href)}"><span class="av-card-title">${icon(page.icon)}${escapeHtml(page.title)}${icon(ArrowRight)}</span> <span class="av-card-text">${text}</span></a></li>`;
    },
  };
  function render(node) {
    return typeof node === "string" ? paragraphs(node).map((p) => `<p>${p}</p>`).join("") : html[node.name](node);
  }
  return nodes.length ? `<div class="av-blocks">${all(nodes)}</div>` : fail(0, "arquivo sem blocos");
}
