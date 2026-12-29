import assert from "node:assert/strict";
import { mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { BoardStore, type ExcalidrawElement } from "../store.ts";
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
  assert.deepEqual(hidden.map((tool) => tool.name), ["save_snapshot", "load_scene", "save_file", "save_scene", "rename_board"]);
});

const drawn = (scene: { elements: ExcalidrawElement[] }) => scene.elements.filter((e) => !e.isDeleted);

test("o que só o editor cria é guardado como veio, também quando o agent o move", (t) => {
  const { store } = setup(t);
  const { meta, scene } = store.create("A", [box("a")]);
  const base = scene.elements[0];
  const elements = [
    { ...base, id: "img", type: "image", fileId: "f1", scale: [1, 1], crop: null, index: "a1" },
    { ...base, id: "quadro", type: "frame", name: "Etapa 1" },
    { ...base, id: "site", type: "embeddable", link: "https://example.com" },
  ];
  const files = { f1: { id: "f1", dataURL: "data:image/png;base64,AA" }, solto: { id: "solto" } };
  const saved = store.saveScene(meta.id, { elements: structuredClone(elements), files });
  assert.deepEqual(store.get(meta.id)!.scene.elements, elements);
  assert.deepEqual([Object.keys(saved.scene.files), saved.missing], [["f1"], []]);
  const moved = store.updateElements(meta.id, { update: [{ id: "img", x: 50 }] }).scene.elements[0];
  assert.deepEqual([moved.type, moved.x, moved.fileId, moved.index], ["image", 50, "f1", "a1"]);
  assert.throws(() => store.saveScene(meta.id, { elements: [{ type: "image" } as unknown as ExcalidrawElement] }), /sem `id`/);
});

test("a quebra automática não vira definitiva, e o texto novo do agent vale", (t) => {
  const { store } = setup(t);
  const { meta, scene } = store.create("A", [{ id: "t", type: "text", x: 0, y: 0, text: "um rótulo longo" }]);
  const wrapped = { ...scene.elements[0], text: "um rótulo\nlongo", originalText: "um rótulo longo" };
  store.saveScene(meta.id, { elements: [wrapped] });
  const read = () => store.get(meta.id)!.scene.elements[0];
  assert.deepEqual([read().text, read().originalText], ["um rótulo\nlongo", "um rótulo longo"]);
  store.updateElements(meta.id, { update: [{ id: "t", x: 9 }] });
  assert.equal(read().originalText, "um rótulo longo");
  store.updateElements(meta.id, { update: [{ id: "t", text: "outro" }] });
  assert.equal(read().originalText, "outro");
});

test("o rótulo acompanha a forma que o agent move, redimensiona ou remove", (t) => {
  const { store } = setup(t);
  const { meta, scene } = store.create("A", [{ ...box("a"), text: "Um" }]);
  const label = scene.elements.find((e) => e.type === "text")!;
  const next = store.updateElements(meta.id, { update: [{ id: "a", x: 500, width: 280 }] }).scene.elements;
  const moved = next.find((e) => e.id === label.id)!;
  assert.deepEqual([moved.x, moved.y, moved.version > label.version], [label.x + 550, label.y, true]);
  const removed = store.updateElements(meta.id, { remove: ["a", label.id] });
  assert.deepEqual([drawn(removed.scene), removed.ignored], [[], []]);
});

test("um traço à mão sem pontos válidos é recusado, e o válido sai com o que o Excalidraw lê", (t) => {
  const { store } = setup(t);
  const line = (points?: unknown) => [{ id: "f", type: "freedraw", x: 0, y: 0, points }];
  for (const points of [undefined, [], [[0, 0]], [[0, 0], [1]], [[0, 0], [1, "2"]], [[0, 0], null], "0,0"]) {
    assert.throws(() => store.create("A", line(points)), /points/);
  }
  const { scene } = store.create("A", line([[0, 0], [30, -10], [10, 20]]));
  const { width, height, pressures, simulatePressure } = scene.elements[0];
  assert.deepEqual([width, height, pressures, simulatePressure], [30, 30, [], true]);
  assert.equal(store.list().length, 1);
});

test("os ids que não existem voltam para o agent, e sem mudança o quadro não conta como alterado", (t) => {
  const { store } = setup(t);
  const { meta } = store.create("A", [box("a")]);
  const call = (args: Record<string, unknown>) => JSON.parse((invoke(store, {}, "update_board", { id: meta.id, ...args }, {}).content[0] as { text: string }).text);
  const wrong = call({ update: [{ id: "x", x: 1 }], remove: ["y"] });
  assert.deepEqual([wrong.ignored, wrong.meta.updated_at], [["y", "x"], meta.updated_at]);
  assert.equal(call({ update: [{ id: "a", x: 1 }] }).ignored, undefined);
  assert.deepEqual(call({ remove: ["a"] }).ignored, undefined);
  assert.deepEqual(call({ remove: ["a"] }).ignored, ["a"]);
});

test("o apagado sai do arquivo depois de um dia", (t) => {
  const { store } = setup(t);
  const { meta, scene } = store.create("A", [box("a"), box("b"), box("c")]);
  const [a, b, c] = scene.elements;
  const old = Date.now() - 25 * 60 * 60 * 1000;
  const saved = store.saveScene(meta.id, { elements: [{ ...a, updated: old }, { ...b, isDeleted: true, updated: old }, { ...c, isDeleted: true }] });
  assert.deepEqual(saved.scene.elements.map((e) => e.id), ["a", "c"]);
});

test("a imagem do quadro avisa quando é de uma versão anterior, e a atrasada não troca a nova", (t) => {
  const { store } = setup(t);
  const { meta } = store.create("A", [box("a")]);
  const image = () => invoke(store, {}, "get_board_image", { id: meta.id }, {});
  const snap = (png: string, updated_at: string) => invoke(store, {}, "save_snapshot", { id: meta.id, png_base64: png, updated_at }, {});
  assert.equal(image().isError, true);
  snap("AAAA", meta.updated_at);
  assert.deepEqual(image().content.map((c) => c.type), ["image"]);
  const next = store.updateElements(meta.id, { add: [box("b")] }).meta;
  assert.deepEqual(image().content.map((c) => c.type), ["text", "image"]);
  snap("BBBB", next.updated_at);
  snap("AAAA", meta.updated_at);
  assert.deepEqual(image().content, [{ type: "image", data: "BBBB", mimeType: "image/png" }]);
  store.updateElements(meta.id, { remove: ["a", "b"] });
  assert.equal(image().isError, true);
});

test("um quadro grande cabe na resposta do agent sem os pontos dos traços", (t) => {
  const { store } = setup(t);
  const points = Array.from({ length: 60_000 }, (_, i) => [i, i % 7]);
  const { meta } = store.create("A", [{ id: "f", type: "freedraw", x: 0, y: 0, points }, box("a")]);
  const reply = invoke(store, {}, "get_board", { id: meta.id }, {});
  assert.ok(!reply.isError && JSON.stringify(reply).length < 512 * 1024);
  const { elements } = JSON.parse((reply.content[0] as { text: string }).text).scene;
  assert.deepEqual([elements[0].points, elements[0].points_omitted, elements[1].id], [undefined, 60_000, "a"]);
});
