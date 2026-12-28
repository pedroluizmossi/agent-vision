import fs from "node:fs";
import path from "node:path";
import { expect, it } from "vitest";
import { bordersItself, check, compile } from "@/components/json-render/spec";
import { panelId } from "@/components/json-render/answer";
import { catalog } from "@/components/json-render/catalog";
const line = (path: string, value: unknown) => JSON.stringify({ op: "add", path, value });
const el = (type: string, props: object, children: string[] = [], extra: object = {}) => ({ type, props, children, ...extra });
const run = (...l: string[]) => { const s = compile(l.join("\n")); return s ? check(s).error : "ilegível"; };

it("aceita um painel simples", () => expect(run(line("/root", "a"), line("/elements/a", el("Text", { text: "oi" })))).toBeNull());
it("aceita campo opcional ausente e estado ligado", () => expect(run(line("/root", "a"),
  line("/elements/a", el("Input", { label: "Nome", value: { $bindState: "/nome" } })), line("/state", { nome: "" }))).toBeNull());
it("aceita expressão num campo de texto obrigatório", () => expect(run(line("/root", "a"),
  line("/elements/a", el("Text", { text: { $state: "/x" } })), line("/state", { x: "oi" }))).toBeNull());
it("recusa componente fora do catálogo", () => expect(run(line("/root", "a"), line("/elements/a", el("Iframe", { src: "https://x" })))).not.toBeNull());
it("recusa filho que não existe", () => expect(run(line("/root", "a"), line("/elements/a", el("Stack", {}, ["b"])))).not.toBeNull());
it("recusa prop de tipo errado", () => expect(run(line("/root", "a"), line("/elements/a", el("Progress", { label: "x", value: "muito", max: 10 })))).not.toBeNull());
it("recusa ação fora do catálogo", () => expect(run(line("/root", "a"),
  line("/elements/a", el("Button", { label: "x" }, [], { on: { press: { action: "apagar_tudo", params: {} } } })))).not.toBeNull());
it("monta o que já chegou com a última linha cortada", () => expect(compile(`${line("/root", "a")}\n${line("/elements/a", el("Text", { text: "oi" }))}\n{"op":"add","pa`)?.elements.a).toBeTruthy());
it("traz de volta o visible que o agent deixou fora do value", () => {
  const visible = { $state: "/aba", eq: "a" };
  const spec = compile([line("/root", "a"), JSON.stringify({ op: "add", path: "/elements/a", value: el("Text", { text: "oi" }), visible })].join("\n"));
  expect(spec?.elements.a?.visible).toEqual(visible);
});
it("só dispensa a moldura quando todo o conteúdo já tem borda", () => {
  const borders = (root: object, more: Record<string, object> = {}) =>
    bordersItself({ root: "r", elements: { r: root, ...more } } as unknown as Parameters<typeof bordersItself>[0]);
  const [card, text] = [el("Card", {}), el("Text", { text: "oi" })];
  for (const type of ["Card", "TaskCard", "Table", "Preview"]) expect(borders(el(type, {}))).toBe(true);
  expect(borders(el("Grid", { columns: 2 }, ["a", "b"]), { a: card, b: el("Stack", {}, ["c"]), c: card })).toBe(true);
  expect(borders(text)).toBe(false);
  expect(borders(el("Stack", {}, ["a", "b"]), { a: card, b: text })).toBe(false);
  expect(borders(el("Stack", {}))).toBe(false);
  // Ainda chegando: falta um filho, ou o texto cortado fechou um ciclo.
  expect(borders(el("Stack", {}, ["a", "b"]), { a: card })).toBe(false);
  expect(borders(el("Stack", {}, ["r"]))).toBe(false);
});
it("a página de referência ensina todos os componentes do catálogo", () => {
  const page = fs.readFileSync(path.resolve(import.meta.dirname, "../../docs/referencia/paineis.md"), "utf8");
  for (const name of Object.keys(catalog.data.components)) expect(page).toMatch(new RegExp(`\\b${name} \\{`));
});
it("nunca deixa passar um watch, nem escondido em props", () => {
  const watch = { "/x": { action: "reply", params: { text: "oi" } } };
  for (const element of [el("Text", { text: "oi" }, [], { watch }), el("Text", { text: "oi", watch })]) {
    const spec = compile([line("/root", "a"), line("/elements/a", element)].join("\n"))!;
    expect(check(spec).spec.elements.a).not.toHaveProperty("watch");
  }
});
// A mesma marca está em `panels.rs` (`a_marca_e_a_mesma_do_app`): por ela o app sabe qual painel o daemon recusou.
it("a marca do painel é a mesma do daemon", () => expect(panelId('{"op":"add","path":"/root","value":"ação 🎢"}\n')).toBe("937e59328ba33fc9"));

// Os mesmos casos rodam no daemon (`o_daemon_e_o_app_concordam`). `daemonOnly`: desenha, mas não serve para nada, e só ele avisa.
const CASES = JSON.parse(fs.readFileSync(path.resolve(import.meta.dirname, "../../crates/core/src/panels/cases.json"), "utf8")) as { name: string; ok: boolean; code: string; daemonOnly?: boolean }[];
it.each(CASES)("concorda com o daemon: $name", ({ ok, code, daemonOnly }) => {
  const spec = compile(code);
  expect(!!spec && check(spec).error === null).toBe(ok || !!daemonOnly);
});
