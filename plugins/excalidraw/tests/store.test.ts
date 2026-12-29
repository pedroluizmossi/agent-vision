import assert from "node:assert/strict";
import { mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { BoardStore } from "../store.ts";
import { catalog, invoke } from "../tools.ts";

function setup(t: { after: (fn: () => void) => void }) {
  const dir = mkdtempSync(join(tmpdir(), "excalidraw-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return { dir, store: new BoardStore(dir) };
}
const box = (id: string, x = 0) => ({ id, type: "rectangle", x, y: 0 });

test("o editor e o agent mudam o mesmo quadro e nada se perde", (t) => {
  const { store } = setup(t);
  const { meta, scene } = store.create("A", [box("a"), box("b"), box("c")]);
  const opened = structuredClone(scene.elements);
  // O agent acrescenta um e apaga outro enquanto o usuário arrasta o primeiro.
  store.updateElements(meta.id, { add: [box("d")], remove: ["b"] });
  opened[0] = { ...opened[0], x: 50, version: opened[0].version + 1 };
  const saved = store.saveScene(meta.id, { elements: opened }, undefined, meta.updated_at);
  assert.equal(saved.merged, true);
  const visible = saved.scene.elements.filter((e) => !e.isDeleted);
  assert.deepEqual(visible.map((e) => [e.id, e.x]), [["a", 50], ["c", 0], ["d", 0]]);
  // Sem mudança no meio, vale a cena do editor.
  const next = store.saveScene(meta.id, { elements: [visible[0]] }, undefined, saved.meta.updated_at);
  assert.equal(next.merged, false);
  assert.equal(next.scene.elements.length, 1);
});

test("o texto sai com o que o Excalidraw exige, e o rótulo de uma forma vira um texto preso a ela", (t) => {
  const { store } = setup(t);
  const { meta, scene } = store.create("A", [{ ...box("a"), text: "Um" }, { id: "t", type: "text", x: 0, y: 0, text: "Solto" }]);
  const texts = scene.elements.filter((e) => e.type === "text");
  assert.equal(texts.length, 2);
  for (const e of texts) assert.ok(e.lineHeight === 1.25 && e.originalText === e.text && e.fontSize! > 0);
  const label = texts.find((e) => e.containerId === "a")!;
  assert.deepEqual(scene.elements[0].boundElements, [{ id: label.id, type: "text" }]);
  assert.equal(scene.elements[0].text, undefined);
  // Mudar o rótulo pela forma muda o mesmo texto.
  const next = store.updateElements(meta.id, { update: [{ id: "a", text: "Dois" }] }).scene.elements.filter((e) => e.containerId === "a");
  assert.deepEqual(next.map((e) => [e.id, e.text, e.originalText]), [[label.id, "Dois", "Dois"]]);
});

test("renomear não conta como mudança do desenho", (t) => {
  const { store } = setup(t);
  const { meta } = store.create("A");
  assert.equal(store.rename(meta.id, "B").updated_at, meta.updated_at);
  assert.equal(store.get(meta.id)?.meta.title, "B");
});

test("um índice ilegível é um erro, e não uma lista vazia que o próximo quadro grava por cima", (t) => {
  const { dir, store } = setup(t);
  store.create("A");
  writeFileSync(join(dir, "index.json"), "[{");
  assert.throws(() => store.create("B"));
  assert.equal(readdirSync(join(dir, "boards")).length, 1);
});

test("a captura só vale para um quadro que existe, e o id não sai da pasta", (t) => {
  const { store } = setup(t);
  assert.throws(() => store.saveSnapshot("naoexiste", "AAAA"));
  const reply = invoke(store, {}, "save_snapshot", { id: "../../x", png_base64: "AAAA" }, {});
  assert.equal(reply.isError, true);
});

test("o agent não vê o que foi apagado, nem as ferramentas do editor", (t) => {
  const { store } = setup(t);
  const { meta } = store.create("A", [box("a"), box("b")]);
  invoke(store, {}, "update_board", { id: meta.id, remove: ["a"] }, {});
  const reply = invoke(store, {}, "get_board", { id: meta.id }, {});
  const board = JSON.parse((reply.content[0] as { text: string }).text);
  assert.deepEqual(board.scene.elements.map((e: { id: string }) => e.id), ["b"]);
  assert.equal(board.meta.element_count, 1);
  const hidden = catalog().filter((tool) => (tool._meta?.ui as { visibility?: string[] } | undefined)?.visibility?.[0] === "app");
  assert.deepEqual(hidden.map((tool) => tool.name), ["save_snapshot", "load_scene", "save_scene", "rename_board"]);
});
