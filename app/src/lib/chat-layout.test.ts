import { expect, test } from "vitest";
import {
  MAX_LAYOUT_NAME, MAX_SAVED_LAYOUTS, readSavedLayouts, saveLayout,
  CHAT_PIECES, CHAT_PRESETS, CHAT_SLOTS, DEFAULT_CHAT_LAYOUT, accepts, isRequired, piecesAt, readChatLayout, rearrange,
  sameLayout, togglePiece, withPlugins, withoutComposer, type ChatLayout,
} from "./chat-layout";

const all = (layout: ChatLayout) => CHAT_SLOTS.flatMap((slot) => layout.slots[slot]);

test("o padrão tem cada peça uma vez, num lugar que ela aceita, e sobrevive a gravar e ler", () => {
  expect([...all(DEFAULT_CHAT_LAYOUT)].sort()).toEqual([...CHAT_PIECES].sort());
  for (const slot of CHAT_SLOTS) for (const id of DEFAULT_CHAT_LAYOUT.slots[slot]) expect(accepts(id, slot)).toBe(true);
  expect(readChatLayout(JSON.parse(JSON.stringify(DEFAULT_CHAT_LAYOUT)))).toEqual(DEFAULT_CHAT_LAYOUT);
  for (const raw of [null, 3, "x", [], { slots: 1, hidden: {} }, { slots: { status: "a" } }])
    expect(readChatLayout(raw)).toEqual(DEFAULT_CHAT_LAYOUT);
});

test("recusa repetidas, desconhecidas e peça num lugar que ela não aceita", () => {
  const layout = readChatLayout({ slots: { tools: ["files", "files", "toString", "cancel", "plugin.X/y"], line: ["files"] } });
  expect(layout.slots.tools.filter((id) => id === "files")).toHaveLength(1);
  expect(layout.slots.line).not.toContain("files");
  expect(layout.slots.actions).toContain("cancel");
  expect([...all(layout)].sort()).toEqual([...CHAT_PIECES].sort());
});

test("peça nova do app entra ao lado da vizinha padrão, não no fim", () => {
  const saved = { slots: { ...DEFAULT_CHAT_LAYOUT.slots, view: ["details", "level"] }, hidden: [] };
  expect(readChatLayout(saved).slots.view).toEqual(["details", "level", "files"]);
});

test("peça essencial não se esconde, nem por um valor gravado à mão", () => {
  const required = CHAT_PIECES.filter(isRequired);
  expect(required).toEqual(["alerts", "cancel", "coordination", "queue", "stop", "send", "autonomy"]);
  expect(readChatLayout({ hidden: [...required, "cost"] }).hidden).toEqual(["cost"]);
  for (const id of required) expect(togglePiece(DEFAULT_CHAT_LAYOUT, id)).toBe(DEFAULT_CHAT_LAYOUT);
  const hidden = togglePiece(DEFAULT_CHAT_LAYOUT, "files");
  expect(piecesAt(hidden, "view")).toEqual(["level", "details"]);
  expect(sameLayout(togglePiece(hidden, "files"), DEFAULT_CHAT_LAYOUT)).toBe(true);
});

test("a peça do plugin entra no lugar sugerido, e a escolha do usuário vale mais", () => {
  const todo = { key: "plugin.todo/chat", slot: "above" } as const;
  expect(withPlugins(DEFAULT_CHAT_LAYOUT, [todo]).slots.above.at(-1)).toBe("plugin.todo/chat");
  expect(withPlugins(DEFAULT_CHAT_LAYOUT, [{ key: todo.key }]).slots.actions[0]).toBe("plugin.todo/chat");
  const moved = readChatLayout({ slots: { line: ["plugin.todo/chat"] } });
  expect(withPlugins(moved, [todo])).toBe(moved);
});

test("arrumar sem o plugin à mostra não perde o lugar nem o escondido dele", () => {
  const saved = readChatLayout({ slots: { line: ["plugin.todo/chat"] }, hidden: ["plugin.todo/chat"] });
  const lists = Object.fromEntries(CHAT_SLOTS.map((slot) => [slot, saved.slots[slot].filter((id) => !id.startsWith("plugin."))]));
  const next = rearrange(saved, { ...lists, view: ["details", "files", "level"] });
  expect(next.slots.view).toEqual(["details", "files", "level"]);
  expect(next.slots.line).toContain("plugin.todo/chat");
  expect(next.hidden).toEqual(["plugin.todo/chat"]);
});

test("sem o campo na tela, o que foi levado para ele volta às ações", () => {
  const layout = withoutComposer(CHAT_PRESETS.atHand);
  expect(layout.slots.actions).toEqual(expect.arrayContaining(["close", "terminal", "files", "level"]));
  expect(layout.slots.tools).toEqual([]);
});

test("os modelos prontos são válidos", () => {
  for (const preset of Object.values(CHAT_PRESETS)) expect(sameLayout(readChatLayout(preset), preset)).toBe(true);
});

test("salvar com um nome que já existe substitui, sem diferenciar maiúsculas, e a lista tem teto", () => {
  const one = saveLayout([], "  Revisão  ", DEFAULT_CHAT_LAYOUT)!;
  expect(one).toEqual([{ name: "Revisão", layout: DEFAULT_CHAT_LAYOUT }]);
  expect(saveLayout(one, "revisão", CHAT_PRESETS.focus)).toEqual([{ name: "revisão", layout: CHAT_PRESETS.focus }]);
  expect(saveLayout(one, "   ", DEFAULT_CHAT_LAYOUT)).toBeNull();
  const full = Array.from({ length: MAX_SAVED_LAYOUTS }, (_, i) => ({ name: `l${i}`, layout: DEFAULT_CHAT_LAYOUT }));
  expect(saveLayout(full, "mais um", DEFAULT_CHAT_LAYOUT)).toBeNull();
  expect(saveLayout(full, "L3", CHAT_PRESETS.focus)).toHaveLength(MAX_SAVED_LAYOUTS);
});

test("a leitura dos guardados descarta o que não vale e confere cada layout", () => {
  for (const raw of [null, {}, "x", [null, 3, {}, { name: 1 }, { name: " " }]]) expect(readSavedLayouts(raw)).toEqual([]);
  const read = readSavedLayouts([
    { name: "foco", layout: { hidden: ["send", "cost"] } }, { name: "FOCO", layout: null }, { name: "x".repeat(99), layout: null },
  ]);
  expect(read.map((saved) => saved.name)).toEqual(["foco", "x".repeat(MAX_LAYOUT_NAME)]);
  expect(read[0].layout.hidden).toEqual(["cost"]);
  expect(readSavedLayouts(JSON.parse(JSON.stringify(read)))).toEqual(read);
});
