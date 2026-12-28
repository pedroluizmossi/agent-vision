import { describe, expect, test, vi } from "vitest";
import { handleTerminalKey, type TerminalKeyTarget } from "./terminal-keys";

function makeTerm(selection = ""): TerminalKeyTarget & { clearSelection: ReturnType<typeof vi.fn> } {
  let current = selection;
  const clearSelection = vi.fn(() => { current = ""; });
  return {
    hasSelection: () => current.length > 0,
    getSelection: () => current,
    clearSelection,
  };
}

function keyEvent(init: KeyboardEventInit, type: "keydown" | "keyup" = "keydown") {
  const event = new KeyboardEvent(type, { cancelable: true, ...init });
  vi.spyOn(event, "preventDefault");
  return event;
}

describe("handleTerminalKey", () => {
  test("Ctrl+Shift+C e Ctrl+Insert copiam a seleção sem enviar ao PTY", () => {
    const copy = vi.fn(async () => true);
    const term = makeTerm("cargo test");

    const e1 = keyEvent({ key: "C", ctrlKey: true, shiftKey: true });
    expect(handleTerminalKey(e1, term, { copy })).toBe(false);
    expect(e1.preventDefault).toHaveBeenCalled();
    expect(copy).toHaveBeenCalledWith("cargo test");

    copy.mockClear();
    const e2 = keyEvent({ key: "Insert", ctrlKey: true });
    expect(handleTerminalKey(e2, term, { copy })).toBe(false);
    expect(copy).toHaveBeenCalledWith("cargo test");
  });

  test("Ctrl+Shift+C sem seleção ainda bloqueia o envio de ^C ao PTY", () => {
    const copy = vi.fn(async () => true);
    const term = makeTerm("");
    const e = keyEvent({ key: "C", ctrlKey: true, shiftKey: true });
    expect(handleTerminalKey(e, term, { copy })).toBe(false);
    expect(copy).not.toHaveBeenCalled();
  });

  test("Ctrl+C com seleção copia e limpa; sem seleção segue como SIGINT", async () => {
    const copy = vi.fn(async () => true);
    const term = makeTerm("linha");

    const first = keyEvent({ key: "c", ctrlKey: true });
    expect(handleTerminalKey(first, term, { copy })).toBe(false);
    expect(copy).toHaveBeenCalledWith("linha");
    await vi.waitFor(() => expect(term.clearSelection).toHaveBeenCalled());

    const second = keyEvent({ key: "c", ctrlKey: true });
    expect(handleTerminalKey(second, term, { copy })).toBe(true);
  });

  test("Ctrl+Shift+V e Shift+Insert colam quando o terminal aceita entrada", () => {
    const copy = vi.fn(async () => true);
    const paste = vi.fn();
    const term = makeTerm("");

    const e1 = keyEvent({ key: "V", ctrlKey: true, shiftKey: true });
    expect(handleTerminalKey(e1, term, { copy, paste })).toBe(false);
    expect(e1.preventDefault).toHaveBeenCalled();
    expect(paste).toHaveBeenCalledTimes(1);

    const e2 = keyEvent({ key: "Insert", shiftKey: true });
    expect(handleTerminalKey(e2, term, { copy, paste })).toBe(false);
    expect(paste).toHaveBeenCalledTimes(2);

    // keyup não dispara a colagem de novo.
    const up = keyEvent({ key: "V", ctrlKey: true, shiftKey: true }, "keyup");
    expect(handleTerminalKey(up, term, { copy, paste })).toBe(false);
    expect(paste).toHaveBeenCalledTimes(2);
  });

  test("ignora colar em log só leitura e deixa Ctrl+V simples para o evento nativo", () => {
    const copy = vi.fn(async () => true);
    const paste = vi.fn();
    const term = makeTerm("");

    expect(handleTerminalKey(keyEvent({ key: "V", ctrlKey: true, shiftKey: true }), term, { copy })).toBe(true);
    expect(handleTerminalKey(keyEvent({ key: "v", ctrlKey: true }), term, { copy, paste })).toBe(true);
    expect(paste).not.toHaveBeenCalled();
  });

  test("Ctrl+C mantém a seleção quando a cópia falha", async () => {
    const copy = vi.fn(async () => false);
    const term = makeTerm("linha");
    expect(handleTerminalKey(keyEvent({ key: "c", ctrlKey: true }), term, { copy })).toBe(false);
    await copy.mock.results[0]!.value;
    await Promise.resolve();
    expect(term.clearSelection).not.toHaveBeenCalled();
  });

  test("Shift+Enter quebra a linha na TUI de um agent e segue como Enter num shell", () => {
    const copy = vi.fn(async () => true);
    const newline = vi.fn();
    const term = makeTerm("");
    const shiftEnter = () => keyEvent({ key: "Enter", shiftKey: true });

    const down = shiftEnter();
    expect(handleTerminalKey(down, term, { copy, newline })).toBe(false);
    expect(down.preventDefault).toHaveBeenCalled();
    expect(newline).toHaveBeenCalledTimes(1);
    // O keyup da mesma tecla não quebra a linha de novo.
    expect(handleTerminalKey(keyEvent({ key: "Enter", shiftKey: true }, "keyup"), term, { copy, newline })).toBe(false);
    expect(newline).toHaveBeenCalledTimes(1);

    expect(handleTerminalKey(shiftEnter(), term, { copy })).toBe(true);
    expect(handleTerminalKey(keyEvent({ key: "Enter" }), term, { copy, newline })).toBe(true);
    // Enter que confirma uma composição (acento, IME) é do teclado.
    expect(handleTerminalKey(keyEvent({ key: "Enter", shiftKey: true, isComposing: true }), term, { copy, newline })).toBe(true);
    expect(newline).toHaveBeenCalledTimes(1);
  });
});
