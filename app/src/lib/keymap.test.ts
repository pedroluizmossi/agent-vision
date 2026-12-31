import { expect, test } from "vitest";
import {
  bindingsFor,
  chordOf,
  findConflicts,
  formatBinding,
  isModified,
  matchBindings,
  normalizeChord,
  readKeymap,
  wheelChordOf,
} from "./keymap";

const key = (key: string, extra: Partial<KeyboardEvent> = {}) =>
  ({ key, code: "", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...extra }) as KeyboardEvent;

test("a própria tecla + sobrevive à gravação e à leitura", () => {
  const chord = chordOf(key("+", { ctrlKey: true }));
  expect(chord).toBe("mod++");
  expect(normalizeChord(chord!)).toBe("mod++");
  expect(normalizeChord("+")).toBe("+");
  expect(normalizeChord("Shift+Ctrl++")).toBe("mod+shift++");
  expect(formatBinding("mod++", false)).toEqual(["Ctrl++"]);
});

test("acordes: modificadores em ordem, Shift só onde muda a tecla, Alt pela posição física", () => {
  expect(chordOf(key("J", { ctrlKey: true, shiftKey: true }))).toBe("mod+shift+j");
  expect(chordOf(key("k", { metaKey: true }))).toBe("mod+k");
  expect(chordOf(key("?", { shiftKey: true }))).toBe("?");
  expect(chordOf(key("ArrowDown"))).toBe("arrowdown");
  expect(chordOf(key("Escape", { shiftKey: true }))).toBe("shift+escape");
  expect(chordOf(key("¡", { altKey: true, code: "Digit1" }))).toBe("alt+1");
  expect(chordOf(key(" "))).toBe("space");
  expect(chordOf(key("Shift", { shiftKey: true }))).toBeNull();
  expect(normalizeChord("Shift+Ctrl+K")).toBe("mod+shift+k");
});

test("formato para mostrar: Ctrl fora do macOS, símbolos no macOS, um item por acorde", () => {
  expect(formatBinding("mod+k", false)).toEqual(["Ctrl+K"]);
  expect(formatBinding("mod+k", true)).toEqual(["⌘K"]);
  expect(formatBinding("g h", false)).toEqual(["G", "H"]);
  expect(formatBinding("shift+escape", true)).toEqual(["⇧Esc"]);
});

const actions = [
  { id: "go.home", keys: ["g h"] },
  { id: "board.left", keys: ["h", "arrowleft"], scope: "board" },
  { id: "help", keys: ["?"] },
];

test("a busca prefere o escopo mais interno e avisa quando a sequência ainda pode crescer", () => {
  const bindings = bindingsFor(actions, {});
  expect(matchBindings(bindings, ["g"], ["global"])).toEqual({ exact: [], prefix: true });
  expect(matchBindings(bindings, ["g", "h"], ["board", "global"]).exact.map((b) => b.action)).toEqual(["go.home"]);
  expect(matchBindings(bindings, ["h"], ["board", "global"]).exact.map((b) => b.action)).toEqual(["board.left"]);
  // Fora do quadro, `h` não faz nada.
  expect(matchBindings(bindings, ["h"], ["global"]).exact).toEqual([]);
});

test("o keymap do usuário troca ou tira atalhos, e os conflitos aparecem", () => {
  const bindings = bindingsFor(actions, { help: ["g"], "board.left": [] });
  expect(bindings.filter((b) => b.action === "board.left")).toEqual([]);
  expect(findConflicts(bindings).map(([a, b]) => [a.action, b.action])).toEqual([["go.home", "help"]]);
  // O mesmo atalho num escopo interno não é conflito: com o foco ali, ele tem a vez.
  expect(findConflicts(bindingsFor([...actions, { id: "board.help", keys: ["?"], scope: "board" }], {}))).toEqual([]);
});

test("o keymap salvo é conferido e normalizado", () => {
  expect(readKeymap("lixo")).toEqual({});
  expect(readKeymap({ a: ["Ctrl+J", "ctrl+j", 3, ""], b: "x", c: [] })).toEqual({ a: ["mod+j"], c: [] });
});

test("o atalho salvo de uma ação que saiu do app é ignorado", async () => {
  const { APP_ACTIONS } = await import("./app-actions");
  const saved = readKeymap({ "tasks.templates": ["mod+shift+m"], "tasks.delegate": ["mod+shift+m"] });
  const bindings = bindingsFor(APP_ACTIONS, saved).filter((binding) => binding.sequence.join(" ") === "mod+shift+m");
  expect(bindings.map((binding) => binding.action)).toEqual(["tasks.delegate"]);
});

test("os atalhos padrão do app não brigam entre si", async () => {
  const { APP_ACTIONS } = await import("./app-actions");
  expect(findConflicts(bindingsFor(APP_ACTIONS, {})).map(([a, b]) => [a.action, b.action])).toEqual([]);
});

test("a rodinha com modificador é um acorde; sozinha, não", () => {
  const wheel = { deltaX: 0, deltaY: -100, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false };
  expect(wheelChordOf(wheel)).toBeNull();
  expect(wheelChordOf({ ...wheel, ctrlKey: true })).toBe("mod+wheelup");
  // Com Shift, o navegador entrega a rodinha na horizontal.
  expect(wheelChordOf({ ...wheel, shiftKey: true, deltaY: 0, deltaX: 100 })).toBe("shift+wheeldown");
  expect(isModified("shift+wheeldown")).toBe(true);
  expect(formatBinding("mod+alt+wheelup", false)).toEqual(["Ctrl+Alt+Scroll ↑"]);
});
