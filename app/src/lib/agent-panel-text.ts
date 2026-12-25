// Um painel (ADR 0066) como texto, para copiar a resposta e para os resumos que não o desenham. Lê só o que o agent escreve
// de fato (JSONL de `add`, ou o objeto inteiro), sem a biblioteca, que só carrega quando há um painel na tela. A `av` e a
// exportação têm a versão do daemon (`crates/core/src/panels/text.rs`).
import i18next from "i18next";
import { hasPanel } from "./agent-panel";

type Json = Record<string, unknown>;
type Element = { type?: string; props?: Json; children?: unknown[]; repeat?: { statePath?: unknown }; visible?: unknown };

const FENCE = /^([ \t]*)(`{3,}|~{3,})spec[^\n]*\n([\s\S]*?)(?:\n[ \t]*\2[ \t]*(?=\n|$)|$(?![\s\S]))/gm;
const MAX_DRAWN = 1000;
const isObject = (value: unknown): value is Json => !!value && typeof value === "object" && !Array.isArray(value);

function read(code: string): Json {
  try {
    const whole: unknown = JSON.parse(code);
    if (isObject(whole) && !("op" in whole)) return whole;
  } catch { /* é JSONL */ }
  const doc: Json = {};
  for (const line of code.split("\n")) {
    try {
      const { path, value } = JSON.parse(line) as { path?: unknown; value?: unknown };
      const keys = String(path).split("/").slice(1).map((key) => key.replaceAll("~1", "/").replaceAll("~0", "~"));
      const last = keys.pop();
      if (last === undefined || keys.length > 32 || [...keys, last].includes("__proto__")) continue;
      let at: unknown = doc;
      for (const key of keys) at = Array.isArray(at) ? at[Number(key)] : isObject(at) ? (at[key] ??= {}) : undefined;
      if (Array.isArray(at)) at.push(value);
      else if (isObject(at)) at[last] = value;
    } catch { /* linha que não se lê não aparece */ }
  }
  return doc;
}

function draw(code: string): string {
  const doc = read(code);
  const elements = (isObject(doc.elements) ? doc.elements : {}) as Record<string, Element>;
  const lookup = (path: string, item: unknown) => {
    const [from, keys] = path.startsWith("/") ? [doc.state, path.slice(1).split("/")] : [item, path ? [path] : []];
    return keys.reduce<unknown>((at, key) => (at && typeof at === "object" ? (at as Json)[key] : undefined), from);
  };
  const scalar = (value: unknown): string => typeof value === "boolean" ? i18next.t(value ? "agentPanel.yes" : "agentPanel.no")
    : typeof value === "string" || typeof value === "number" ? String(value) : "";
  const plain = (value: unknown, item: unknown): string => {
    if (!isObject(value)) return scalar(value);
    if (typeof value.$template === "string") return value.$template.replace(/\$\{([^}]*)\}/g, (_, path: string) => scalar(lookup(path, item)));
    const path = value.$state ?? value.$bindState ?? value.$item ?? value.$bindItem;
    return typeof path === "string" ? scalar(lookup(path, item)) : "";
  };
  const out: string[] = [];
  const block = (text: string) => { if (text) out.push("", text, ""); };
  const row = (cells: unknown, item: unknown) => `| ${(Array.isArray(cells) ? cells : []).map((cell) => plain(cell, item).replaceAll("|", "\\|").replaceAll("\n", " ")).join(" | ")} |`;
  let drawn = 0;
  const visit = (id: unknown, item: unknown, depth: number) => {
    const element = typeof id === "string" && Object.hasOwn(elements, id) ? elements[id] : undefined;
    if (!isObject(element) || depth > 40 || ++drawn > MAX_DRAWN) return;
    // O que só aparece depois de um clique (um "obrigado") não faz parte; o conteúdo das abas, sim.
    const shown = element.visible;
    if (isObject(shown) && typeof shown.$state === "string" && Object.keys(shown).length === 1 && !lookup(shown.$state, item)) return;
    const props = isObject(element.props) ? element.props : {};
    const get = (name: string) => plain(props[name], item);
    const list = (name: string) => (Array.isArray(props[name]) ? props[name] as unknown[] : []);
    switch (element.type) {
      case "Card": block(get("title") && `**${get("title")}**`); block(get("description")); break;
      case "Text": block(get("text")); break;
      case "Badge": out.push(`- ${get("label")}`); break;
      case "Metric": out.push(`- ${get("label")}: **${get("value")}**${get("detail") && ` (${get("detail")})`}`); break;
      case "Progress": out.push(`- ${get("label")}: ${get("value")}/${get("max")}`); break;
      case "Table": block([row(props.columns, item), `|${" --- |".repeat(list("columns").length)}`, ...list("rows").map((cells) => row(cells, item))].join("\n")); break;
      case "BarChart":
        block(`**${get("label")}**`);
        for (const point of list("points")) if (isObject(point)) out.push(`- ${plain(point.label, item)}: ${plain(point.value, item)}`);
        break;
      case "LineChart": case "Preview": out.push(`- ${get("label")}: \`${get("file")}\``); break;
      case "Image": out.push(`- ${get("alt")}: \`${get("path")}\``); break;
      case "TaskCard": out.push(`- \`${get("id").slice(0, 8)}\``); break;
      case "Input": case "Select": case "Slider": out.push(`- ${get("label")}: ${get("value") || "—"}`); break;
      case "Checkbox": out.push(`- ${get("label")}: ${get("checked") || i18next.t("agentPanel.no")}`); break;
    }
    const path = element.repeat?.statePath;
    const items = typeof path === "string" ? lookup(path, item) : undefined;
    for (const one of Array.isArray(items) ? items : [item]) for (const child of Array.isArray(element.children) ? element.children : []) visit(child, one, depth + 1);
  };
  visit(doc.root, undefined, 0);
  return out.join("\n").replace(/\n{3,}/g, "\n\n").trim();
}

/** O texto com cada painel no lugar do JSON dele; sem painel, o texto como veio. */
export function panelsAsText(text: string): string {
  if (!hasPanel(text)) return text;
  return text.replace(FENCE, (whole, _indent, _mark, code: string) => (hasPanel(`\`\`\`spec\n${code}`) ? draw(code) : whole)).trim();
}
