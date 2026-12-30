import assert from "node:assert/strict";
import { mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { BoardStore, type ExcalidrawElement } from "../store.ts";
import { edgePoint, imageSize } from "../layout.ts";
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
  assert.deepEqual(hidden.map((tool) => tool.name), ["save_snapshot", "load_scene", "save_file", "save_scene_part", "save_scene"]);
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

const byId = (elements: ExcalidrawElement[], id: string) => elements.find((e) => e.id === id)!;
/** As duas pontas da seta, no quadro. */
const ends = (arrow: ExcalidrawElement) => [arrow.points![0]!, arrow.points!.at(-1)!].map(([x, y]) => [arrow.x + x, arrow.y + y]);

test("a seta presa encosta nas formas, e as duas guardam a ligação", (t) => {
  const { store } = setup(t);
  // Cada forma tem 180 x 90. A seta vem antes delas na lista.
  const { scene } = store.create("A", [{ id: "s", type: "arrow", from: "a", to: "b", text: "vai" }, box("a"), box("b", 400)]);
  const arrow = byId(scene.elements, "s");
  assert.deepEqual(ends(arrow), [[186, 45], [394, 45]]);
  assert.deepEqual([arrow.startBinding, arrow.endBinding], [{ elementId: "a", focus: 0, gap: 6 }, { elementId: "b", focus: 0, gap: 6 }]);
  for (const id of ["a", "b"]) assert.deepEqual(byId(scene.elements, id).boundElements, [{ id: "s", type: "arrow" }]);
  const label = scene.elements.find((e) => e.containerId === "s")!;
  assert.equal(label.x + label.width / 2, 290);
  assert.equal("from" in arrow || "to" in arrow, false);
});

test("a ponta sai pela borda de cada tipo de forma", (t) => {
  const { store } = setup(t);
  const shape = (type: string) => store.create("A", [{ id: "a", type, x: 0, y: 0, width: 100, height: 100 }]).scene.elements[0]!;
  const near = ([x, y]: number[]) => [Math.round(x!), Math.round(y!)];
  assert.deepEqual(near(edgePoint(shape("rectangle"), [150, 150])), [104, 104]);
  assert.deepEqual(near(edgePoint(shape("ellipse"), [150, 150])), [90, 90]);
  assert.deepEqual(near(edgePoint(shape("diamond"), [150, 150])), [79, 79]);
  assert.deepEqual(near(edgePoint(shape("rectangle"), [50, 50])), [50, -6]);
});

test("a seta e o rótulo dela acompanham a forma que o agent move, e soltam a que ele apaga", (t) => {
  const { store } = setup(t);
  const { meta } = store.create("A", [box("a"), box("b", 400), { id: "s", type: "arrow", from: "a", to: "b", text: "vai" }]);
  let { scene } = store.updateElements(meta.id, { update: [{ id: "b", x: 0, y: 400 }] });
  assert.deepEqual(ends(byId(scene.elements, "s")), [[90, 96], [90, 394]]);
  const label = scene.elements.find((e) => e.containerId === "s")!;
  assert.deepEqual([label.x + label.width / 2, label.y + label.height / 2].map(Math.round), [90, 245]);
  ({ scene } = store.updateElements(meta.id, { remove: ["b"] }));
  assert.equal(byId(scene.elements, "s").endBinding, null);
  assert.equal((byId(scene.elements, "s").startBinding as { elementId: string }).elementId, "a");
  // Solta à mão: a forma também esquece a seta.
  ({ scene } = store.updateElements(meta.id, { update: [{ id: "s", from: null }] }));
  assert.equal(byId(scene.elements, "s").startBinding, null);
  assert.deepEqual(byId(scene.elements, "a").boundElements, []);
});

test("uma ligação errada é recusada, e o quadro fica como estava", (t) => {
  const { store } = setup(t);
  const { meta } = store.create("A", [box("a"), box("b", 400)]);
  const add = (element: Record<string, unknown>) => () => store.updateElements(meta.id, { add: [element] });
  assert.throws(add({ id: "s", type: "arrow", from: "a", to: "sumiu" }), /não pode ligar `sumiu`/);
  assert.throws(add({ id: "s", type: "arrow", from: "a", to: "a" }), /a ela mesma/);
  assert.throws(add({ id: "r", type: "rectangle", from: "a" }), /só valem numa seta/);
  assert.throws(add({ id: "m", type: "frame", children: ["nada"] }), /não pode ter `nada`/);
  assert.equal(store.get(meta.id)!.scene.elements.length, 2);
  assert.equal(store.get(meta.id)!.meta.updated_at, meta.updated_at);
});

test("a seta em cotovelo, que só o editor traça, fica como o usuário deixou", (t) => {
  const { store } = setup(t);
  const { meta, scene } = store.create("A", [box("a"), box("b", 400), { id: "s", type: "arrow", from: "a", to: "b" }]);
  const elements = scene.elements.map((e) => (e.id === "s" ? { ...e, elbowed: true, version: e.version + 1 } : e));
  store.saveScene(meta.id, { elements });
  const after = store.updateElements(meta.id, { update: [{ id: "b", y: 300 }] }).scene.elements;
  assert.deepEqual(byId(after, "s").points, byId(elements, "s").points);
});

test("a moldura se ajusta ao que tem dentro, leva tudo junto e solta quando sai", (t) => {
  const { store } = setup(t);
  const { meta, scene } = store.create("A", [{ ...box("a"), text: "Um" }, box("b", 300), box("fora", 900), { id: "m", type: "frame", name: "Entrada", children: ["a", "b"] }]);
  const frame = byId(scene.elements, "m");
  assert.deepEqual([frame.name, frame.x, frame.y, frame.width, frame.height], ["Entrada", -24, -24, 528, 138]);
  const label = scene.elements.find((e) => e.containerId === "a")!;
  assert.deepEqual(["a", "b", "fora", label.id].map((id) => byId(scene.elements, id).frameId), ["m", "m", null, "m"]);
  let next = store.updateElements(meta.id, { update: [{ id: "m", x: 76 }] }).scene.elements;
  assert.deepEqual(["a", "b", "fora"].map((id) => byId(next, id).x), [100, 400, 900]);
  assert.equal(byId(next, label.id).x, label.x + 100);
  // A lista é completa: quem não está nela sai.
  next = store.updateElements(meta.id, { update: [{ id: "m", children: ["b"] }] }).scene.elements;
  assert.deepEqual(["a", "b", label.id].map((id) => byId(next, id).frameId), [null, "m", null]);
  next = store.updateElements(meta.id, { remove: ["m"] }).scene.elements;
  assert.deepEqual([byId(next, "b").frameId, byId(next, "b").isDeleted], [null, false]);
});

test("traço, transparência, link e grupo valem, e um valor desconhecido vira o padrão", (t) => {
  const { store } = setup(t);
  const { scene } = store.create("A", [
    { ...box("a"), text: "Um", strokeStyle: "dashed", opacity: 40, link: "https://exemplo.com", groupIds: ["g"] },
    { ...box("b"), strokeStyle: "ondulado", fillStyle: "x", opacity: 900 },
  ]);
  const [a, b] = [byId(scene.elements, "a"), byId(scene.elements, "b")];
  assert.deepEqual([a.strokeStyle, a.opacity, a.link, a.groupIds], ["dashed", 40, "https://exemplo.com", ["g"]]);
  assert.deepEqual([b.strokeStyle, b.fillStyle, b.opacity], ["solid", "solid", 100]);
  assert.deepEqual(scene.elements.find((e) => e.containerId === "a")!.groupIds, ["g"]);
});

const png = (width: number, height: number) => {
  const data = Buffer.alloc(32);
  Buffer.from("89504e470d0a1a0a", "hex").copy(data);
  data.writeUInt32BE(width, 16);
  data.writeUInt32BE(height, 20);
  return data;
};

test("a imagem entra com a proporção do arquivo, e só com o que o daemon entregou", (t) => {
  const { store } = setup(t);
  const { meta } = store.create("A", [box("a")]);
  const images = { path: { mime_type: "image/png", data: png(960, 480).toString("base64") } };
  const add = (args: object, context: object = { images }) => {
    const result = invoke(store, {}, "add_image", { id: meta.id, path: "tela.png", x: 10, y: 20, ...args }, context);
    return { error: result.isError, reply: result.isError ? null : JSON.parse(String(result.content[0]!.text)) };
  };
  assert.deepEqual([add({}).reply.element.width, add({}).reply.element.height], [480, 240]);
  assert.equal(add({ width: 100 }).reply.element.height, 50);
  assert.equal(add({}, {}).error, true);
  assert.equal(add({ frameId: "nada" }).error, true);
  const { scene } = store.get(meta.id)!;
  const added = scene.elements.filter((e) => e.type === "image");
  assert.equal(added.length, 3);
  // O mesmo arquivo é guardado uma vez só.
  assert.deepEqual(Object.keys(scene.files), [added[0]!.fileId]);
});

test("o tamanho sai do cabeçalho de cada formato", () => {
  assert.deepEqual(imageSize(png(3, 4), "image/png"), { width: 3, height: 4 });
  assert.deepEqual(imageSize(Buffer.from("474946383961" + "0500" + "0600", "hex"), "image/gif"), { width: 5, height: 6 });
  assert.deepEqual(imageSize(Buffer.from("ffd8" + "ffe00004aaaa" + "ffc0001108" + "0008" + "0007" + "0301", "hex"), "image/jpeg"), { width: 7, height: 8 });
  assert.deepEqual(imageSize(Buffer.from('<?xml version="1.0"?><svg viewBox="0 0 30 20" stroke-width="2">'), "image/svg+xml"), { width: 30, height: 20 });
  assert.equal(imageSize(Buffer.from("x"), "image/avif"), null);
});

test("a cópia leva as imagens e muda sem mexer no original", (t) => {
  const { store } = setup(t);
  const { meta } = store.create("Mapa", [box("a")]);
  store.addImage(meta.id, { mimeType: "image/png", base64: png(10, 10).toString("base64") }, {});
  const copy = store.duplicate(meta.id);
  assert.equal(copy.title, "Mapa (cópia)");
  store.updateElements(copy.id, { remove: ["a"] });
  assert.equal(byId(store.get(meta.id)!.scene.elements, "a").isDeleted, false);
  assert.equal(Object.keys(store.get(copy.id)!.scene.files).length, 1);
  assert.equal(store.list().length, 2);
});
