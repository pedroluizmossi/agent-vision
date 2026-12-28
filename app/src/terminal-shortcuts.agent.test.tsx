import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, test, vi } from "vitest";
import "@/lib/app-actions";
import { useShortcutDispatcher } from "@/lib/actions";
import i18n from "@/lib/i18n";
import { TerminalScreen } from "@/components/TerminalView";

// O xterm não roda no jsdom: um duplo com o campo de entrada, o buffer e o filtro de teclas.
const xterm = vi.hoisted(() => ({ terms: [] as Array<{
  clear: ReturnType<typeof vi.fn>; input: ReturnType<typeof vi.fn>; textarea: HTMLTextAreaElement;
  buffer: { active: { type: string } }; keys?: (event: KeyboardEvent) => boolean;
}> }));
vi.mock("@xterm/xterm", () => ({
  Terminal: class {
    cols = 80; rows = 24;
    buffer = { active: { type: "normal" } };
    clear = vi.fn(); input = vi.fn(); write = vi.fn(); reset = vi.fn(); dispose = vi.fn(); loadAddon = vi.fn();
    onData = vi.fn(); onBinary = vi.fn(); onResize = vi.fn();
    element?: HTMLElement;
    textarea = document.createElement("textarea");
    keys?: (event: KeyboardEvent) => boolean;
    constructor() { xterm.terms.push(this); }
    open(parent: HTMLElement) {
      this.element = document.createElement("div");
      this.element.className = "xterm";
      this.element.append(this.textarea);
      this.textarea.addEventListener("keydown", (event) => this.keys?.(event));
      parent.append(this.element);
    }
    attachCustomKeyEventHandler(keys: (event: KeyboardEvent) => boolean) { this.keys = keys; }
    hasSelection() { return false; }
    getSelection() { return ""; }
    focus() { this.textarea.focus(); }
  },
}));
vi.mock("@xterm/addon-fit", () => ({ FitAddon: class { fit() {} } }));
vi.mock("@xterm/addon-webgl", () => ({ WebglAddon: class { constructor() { throw new Error("sem WebGL"); } } }));
vi.mock("@xterm/addon-search", () => ({
  SearchAddon: class { onDidChangeResults() {} clearDecorations() {} dispose() {} findNext() {} findPrevious() {} },
}));

function Shell() {
  useShortcutDispatcher();
  return (
    <QueryClientProvider client={new QueryClient()}>
      <div data-testid="a"><TerminalScreen id="a" label="Shell A" onExit={() => {}} /></div>
      <div data-testid="b"><TerminalScreen id="b" label="Shell B" onExit={() => {}} /></div>
      <div data-testid="agent"><TerminalScreen id="c" agent label="Agent" onExit={() => {}} /></div>
      <div data-testid="log"><TerminalScreen id="s" url="ws://log" label="Log" onExit={() => {}} /></div>
    </QueryClientProvider>
  );
}

beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
  xterm.terms.length = 0;
  vi.stubGlobal("WebSocket", class { static OPEN = 1; close() {} send() {} });
  Object.defineProperty(document, "fonts", { configurable: true, value: { load: async () => [] } });
});

async function open() {
  render(<Shell />);
  await waitFor(() => expect(xterm.terms.every((term) => term.keys)).toBe(true));
  await waitFor(() => expect(xterm.terms).toHaveLength(4));
  return xterm.terms;
}

const press = (el: Element, key: string) => fireEvent.keyDown(el, { key, ctrlKey: true, shiftKey: true });

test("Ctrl+Shift+F busca só no terminal em foco e Esc devolve o foco a ele", async () => {
  const [a] = await open();
  press(a!.textarea, "F");
  const field = await within(screen.getByTestId("a")).findByRole("textbox", { name: "Buscar no terminal" });
  await waitFor(() => expect(document.activeElement).toBe(field));
  expect(screen.getAllByRole("search")).toHaveLength(1);

  fireEvent.keyDown(field, { key: "Escape" });
  expect(screen.queryByRole("search")).toBeNull();
  expect(document.activeElement).toBe(a!.textarea);
});

test("Ctrl+Shift+K limpa só o shell em foco e nunca uma TUI", async () => {
  const [a, b, agent] = await open();
  press(b!.textarea, "K");
  expect(b!.clear).toHaveBeenCalledTimes(1);
  expect(a!.clear).not.toHaveBeenCalled();

  // Um editor aberto no shell usa a tela alternativa.
  b!.buffer.active.type = "alternate";
  press(b!.textarea, "K");
  expect(b!.clear).toHaveBeenCalledTimes(1);

  press(agent!.textarea, "K");
  expect(agent!.clear).not.toHaveBeenCalled();
});

test("Shift+Enter manda ESC + Enter só no terminal de um agent", async () => {
  const [a, , agent] = await open();
  fireEvent.keyDown(agent!.textarea, { key: "Enter", shiftKey: true });
  expect(agent!.input).toHaveBeenCalledWith("\x1b\r");
  fireEvent.keyDown(a!.textarea, { key: "Enter", shiftKey: true });
  expect(a!.input).not.toHaveBeenCalled();
});

test("o log de um serviço não ganha as teclas do terminal", async () => {
  const log = (await open())[3]!;
  press(log.textarea, "F");
  press(log.textarea, "K");
  expect(screen.queryByRole("search")).toBeNull();
  expect(log.clear).not.toHaveBeenCalled();
});
