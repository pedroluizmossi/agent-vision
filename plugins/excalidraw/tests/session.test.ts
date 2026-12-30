import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { BoardStore, type ExcalidrawElement } from "../store.ts";
import { invoke } from "../tools.ts";
import { BoardSession, fileParts, loadScene, ONE_CALL_BYTES, sceneParts, UnsavedError, type BoardMeta } from "../ui-src/src/session.ts";

interface Loaded { meta: BoardMeta; elements: ExcalidrawElement[] }
const box = (id: string, x = 0) => ({ id, type: "rectangle", x, y: 0 });
const turn = () => new Promise((resolve) => setImmediate(resolve));

/** Uma tela de mentira sobre o armazenamento de verdade. */
function setup(t: { after: (fn: () => void) => void }) {
  const dir = mkdtempSync(join(tmpdir(), "excalidraw-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const store = new BoardStore(dir);
  const ui = {
    screen: [] as ExcalidrawElement[],
    shown: [] as [string, boolean][],
    gone: [] as string[],
    errors: [] as string[],
    during: { load: async () => {}, save: async () => {}, idle: async () => {} },
  };
  const session = new BoardSession<Loaded, ExcalidrawElement[]>({
    load: async (id) => {
      const found = store.get(id);
      if (!found) throw new Error(`Quadro não encontrado: ${id}`);
      await ui.during.load();
      return { meta: found.meta, elements: structuredClone(found.scene.elements) };
    },
    save: async (id, base, elements) => {
      await ui.during.save();
      return store.saveScene(id, { elements: structuredClone(elements) }, undefined, base);
    },
    show: (data, same) => {
      ui.screen = data.elements;
      ui.shown.push([data.meta.id, same]);
    },
    idle: () => ui.during.idle(),
    onGone: (id) => ui.gone.push(id),
    onStatus: () => {},
    onError: (error) => ui.errors.push((error as Error).message),
  }, 60_000);
  const draw = (id: string) => {
    ui.screen = [...ui.screen, store.create("rascunho", [box(id)]).scene.elements[0]];
    session.edit(ui.screen);
  };
  const saved = (id: string) => store.get(id)!.scene.elements.filter((e) => !e.isDeleted).map((e) => e.id).sort();
  return { store, session, ui, draw, saved };
}

test("a gravação seguinte não apaga o que o agent desenhou enquanto o usuário desenhava", async (t) => {
  const { store, session, ui, draw, saved } = setup(t);
  const { meta } = store.create("A");
  await session.open(meta.id);
  store.updateElements(meta.id, { add: [box("agente")] });
  draw("a");
  // Outro traço chega com a primeira gravação, que junta as edições, ainda em curso.
  ui.during.save = async () => {
    ui.during.save = async () => {};
    draw("b");
  };
  assert.equal(await session.flush(), true);
  assert.deepEqual(saved(meta.id), ["a", "agente", "b"]);
  await turn();
  await turn();
  assert.deepEqual(ui.screen.map((e) => e.id).sort(), ["a", "agente", "b"]);
  assert.deepEqual(ui.shown, [[meta.id, false], [meta.id, true]]);
  assert.equal(session.dirty, false);
});

test("o que o usuário desenha durante a leitura não se perde nem apaga o do agent", async (t) => {
  const { store, session, ui, draw, saved } = setup(t);
  const { meta } = store.create("A");
  await session.open(meta.id);
  const { meta: changed } = store.updateElements(meta.id, { add: [box("agente")] });
  ui.during.load = async () => {
    ui.during.load = async () => {};
    draw("a");
  };
  await session.touched(changed);
  assert.deepEqual(ui.screen.map((e) => e.id).sort(), ["a", "agente"]);
  assert.deepEqual(saved(meta.id), ["a", "agente"]);
});

test("trocar de quadro leva antes o último traço, e a cena não entra no meio de outro", async (t) => {
  const { store, session, ui, draw, saved } = setup(t);
  const [a, b] = [store.create("A").meta, store.create("B", [box("b")]).meta];
  await session.open(a.id);
  draw("um");
  ui.during.idle = async () => {
    ui.during.idle = async () => {};
    draw("dois");
  };
  await session.open(b.id);
  assert.deepEqual([saved(a.id), saved(b.id)], [["dois", "um"], ["b"]]);
  assert.equal(session.current?.id, b.id);
});

test("uma gravação que falhou continua pendente, e o quadro não é trocado por cima dela", async (t) => {
  const { store, session, ui, draw, saved } = setup(t);
  const [a, b] = [store.create("A").meta, store.create("B").meta];
  await session.open(a.id);
  draw("um");
  ui.during.save = async () => { throw new Error("sem conexão"); };
  await assert.rejects(session.open(b.id), UnsavedError);
  assert.deepEqual([session.current?.id, ui.errors], [a.id, ["sem conexão"]]);
  ui.during.save = async () => {};
  await session.open(b.id);
  assert.deepEqual([saved(a.id), session.current?.id], [["um"], b.id]);
});

test("a atividade de um agent em outro quadro, ou só de leitura, não mexe na tela", async (t) => {
  const { store, session, ui } = setup(t);
  const [a, b] = [store.create("A").meta, store.create("B").meta];
  await session.open(a.id);
  await session.touched(b);
  await session.touched(a);
  assert.equal(ui.shown.length, 1);
  await session.touched(store.updateElements(a.id, { add: [box("x")] }).meta);
  assert.deepEqual(ui.shown, [[a.id, false], [a.id, true]]);
});

test("um quadro apagado pelo agent sai da tela em vez de falhar a cada gravação", async (t) => {
  const { store, session, ui, draw } = setup(t);
  const [a, b] = [store.create("A").meta, store.create("B").meta];
  await session.open(a.id);
  store.delete(a.id);
  draw("um");
  assert.equal(await session.flush(), true);
  assert.deepEqual([ui.gone, ui.errors, session.current], [[a.id], [], null]);
  await session.open(b.id);
  assert.equal(session.current?.id, b.id);
});

test("um quadro com uma foto grande vai e volta em pedaços que cabem numa linha do plugin", async (t) => {
  const { store } = setup(t);
  const { meta } = store.create("A");
  const call = (name: string, args: Record<string, unknown>) => {
    const reply = invoke(store, {}, name, { id: meta.id, ...args }, {});
    assert.ok(JSON.stringify(reply).length < 1024 * 1024, `${name} passou de 1 MiB`);
    const body = (reply.content[0] as { text: string }).text;
    if (reply.isError) throw new Error(body);
    return JSON.parse(body);
  };
  const image = { ...store.create("rascunho", [box("foto")]).scene.elements[0], type: "image", fileId: "f1", status: "saved" };
  const dataURL = `data:image/png;base64,${"A".repeat(3_000_000)}`;
  assert.deepEqual(call("save_scene", { scene: { elements: [image] } }).missing_files, ["f1"]);
  const parts = fileParts(dataURL);
  parts.forEach((data, part) => call("save_file", { file_id: "f1", mime_type: "image/png", part, parts: parts.length, data }));
  let reads = 0;
  const { scene } = await loadScene(async (part) => {
    // O quadro muda no meio da leitura: os pedaços das duas revisões não se misturam.
    if (++reads === 2) store.updateElements(meta.id, { add: [{ ...box("t"), type: "text", text: "Ação “é”" }] });
    return call("load_scene", { part });
  });
  const read = scene as { elements: ExcalidrawElement[]; files: Record<string, { dataURL: string }> };
  assert.equal(read.files.f1.dataURL, dataURL);
  assert.deepEqual(read.elements.map((e) => [e.id, e.type, e.text]), [["foto", "image", undefined], ["t", "text", "Ação “é”"]]);
  assert.deepEqual(call("save_scene", { scene: { elements: read.elements } }).missing_files, []);
  // O agent recebe o quadro sem o base64.
  assert.equal(call("get_board", {}).scene.files, undefined);
});

test("um desenho que não cabe numa chamada é salvo em pedaços, e junta com o do agent", (t) => {
  const { store, saved } = setup(t);
  const { meta } = store.create("A");
  const call = (name: string, args: Record<string, unknown>) => {
    const reply = invoke(store, {}, name, { id: meta.id, ...args }, {});
    const body = (reply.content[0] as { text: string }).text;
    if (reply.isError) throw new Error(body);
    return JSON.parse(body);
  };
  const model = store.create("rascunho", [{ ...box("m"), type: "text", text: "x" }]).scene.elements[0]!;
  const elements = Array.from({ length: 9000 }, (_, i) => ({ ...model, id: `e${i}`, text: "Ação “é” 🎢" }));
  const bytes = new TextEncoder().encode(JSON.stringify({ elements }));
  assert.ok(bytes.length > ONE_CALL_BYTES);
  const parts = sceneParts(bytes);
  assert.ok(parts.length > 1 && parts.every((part) => part.length <= 1024 * 1024));

  store.updateElements(meta.id, { add: [box("agente")] });
  parts.forEach((data, part) => call("save_scene_part", { upload: "u1", part, data }));
  assert.equal(call("save_scene", { upload: "u1", parts: parts.length, base: meta.updated_at }).merged, true);
  assert.equal(saved(meta.id).length, 9001);
  assert.equal(store.get(meta.id)!.scene.elements.find((e) => e.id === "e8999")!.text, "Ação “é” 🎢");

  // Um envio não vale duas vezes, nem incompleto, nem fora de ordem: o quadro fica como estava.
  assert.throws(() => call("save_scene", { upload: "u1", parts: parts.length }), /incompleta/);
  call("save_scene_part", { upload: "u2", part: 0, data: parts[0] });
  assert.throws(() => call("save_scene_part", { upload: "u2", part: 2, data: parts[1] }), /fora de ordem/);
  assert.throws(() => call("save_scene", { upload: "u2", parts: parts.length }), /incompleta/);
  assert.equal(saved(meta.id).length, 9001);
});
