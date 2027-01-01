import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, test, vi } from "vitest";
import "@/lib/app-actions";
import { useShortcutDispatcher } from "@/lib/actions";
import i18n from "@/lib/i18n";
import { TerminalScreen } from "@/components/TerminalView";
import { TerminalMenu } from "@/components/menus/TerminalMenu";
import type { Terminal } from "@xterm/xterm";
import { useState } from "react";

// O xterm não roda no jsdom: um duplo com o campo de entrada, o buffer e o filtro de teclas.
const xterm = vi.hoisted(() => ({ fits: vi.fn(), finds: vi.fn(), terms: [] as Array<{
  clear: ReturnType<typeof vi.fn>; input: ReturnType<typeof vi.fn>; textarea: HTMLTextAreaElement;
  options: Record<string, unknown>; findNext?: ReturnType<typeof vi.fn>; buffer: { active: { type: string } }; keys?: (event: KeyboardEvent) => boolean;
}> }));
vi.mock("@xterm/xterm", () => ({
  Terminal: class {
    cols = 80; rows = 24; options: Record<string, unknown> = {};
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
    selected = "";
    selectAll() { this.selected = "$ ls\na.txt\n\n"; }
    clearSelection() { this.selected = ""; }
    getSelection() { return this.selected; }
    focus() { this.textarea.focus(); }
  },
}));
vi.mock("@xterm/addon-fit", () => ({ FitAddon: class { fit = xterm.fits } }));
vi.mock("@xterm/addon-webgl", () => ({ WebglAddon: class { constructor() { throw new Error("sem WebGL"); } } }));
vi.mock("@xterm/addon-search", () => ({
  SearchAddon: class { onDidChangeResults() {} clearDecorations() {} dispose() {} findNext = xterm.finds; findPrevious() {} },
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

let sockets = 0;
let visible = true;

beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
  xterm.terms.length = 0;
  xterm.fits.mockClear();
  xterm.finds.mockClear();
  sockets = 0;
  visible = true;
  vi.spyOn(Element.prototype, "getClientRects").mockImplementation(() => (visible ? [{}] : []) as never);
  vi.stubGlobal("WebSocket", class { static OPEN = 1; constructor() { sockets += 1; } close() {} send() {} });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
  Object.defineProperty(document, "fonts", { configurable: true, value: { load: async () => [], addEventListener() {}, removeEventListener() {} } });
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

test("o Esc que cancela uma composição (IME) não fecha a busca do terminal", async () => {
  const [a] = await open();
  press(a!.textarea, "F");
  const field = await within(screen.getByTestId("a")).findByRole("textbox", { name: "Buscar no terminal" });
  fireEvent.keyDown(field, { key: "Escape", isComposing: true });
  expect(screen.getByRole("search")).toBeTruthy();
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

test("mudar o tema repinta os terminais abertos sem reconectar", async () => {
  const [a] = await open();
  await waitFor(() => expect(sockets).toBe(4));
  document.documentElement.dataset.avTheme = "dark";
  await waitFor(() => expect(a!.options.theme).toBeTruthy());
  await waitFor(() => expect(a!.options.fontSize).toBe(13));
  expect(sockets).toBe(4);
  expect(xterm.terms).toHaveLength(4);
  delete document.documentElement.dataset.avTheme;
});

test("o terminal escondido não é medido", async () => {
  visible = false;
  await open();
  await waitFor(() => expect(sockets).toBe(4));
  expect(xterm.fits).not.toHaveBeenCalled();
});

test("o texto digitado antes de a busca carregar é buscado assim que ela chega", async () => {
  const [a] = await open();
  press(a!.textarea, "F");
  const field = within(screen.getByTestId("a")).getByRole("textbox", { name: "Buscar no terminal" });
  fireEvent.input(field, { target: { value: "erro" } });
  await waitFor(() => expect(xterm.finds).toHaveBeenCalledWith("erro", expect.objectContaining({ incremental: true })));
  expect(xterm.finds).toHaveBeenCalledTimes(1);
});

const ignore = () => {};

function WithMenu({ agent }: { agent: boolean }) {
  const [term, setTerm] = useState<Terminal>();
  return (
    <QueryClientProvider client={new QueryClient()}>
      <TerminalMenu term={term} cwd="/app" exited={false} restart={() => {}} end={() => {}}>
        <TerminalScreen id="a" agent={agent} label="Tela" onExit={ignore} onTerminal={setTerm} />
      </TerminalMenu>
    </QueryClientProvider>
  );
}

test("o menu do terminal copia toda a saída e só limpa um shell", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
  const shell = render(<WithMenu agent={false} />);
  await waitFor(() => expect(sockets).toBe(1));
  fireEvent.contextMenu(xterm.terms[0]!.textarea);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Copiar toda a saída" }));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith("$ ls\na.txt"));
  await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
  fireEvent.contextMenu(xterm.terms[0]!.textarea);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Limpar terminal" }));
  await waitFor(() => expect(xterm.terms[0]!.clear).toHaveBeenCalledTimes(1));
  shell.unmount();

  render(<WithMenu agent />);
  await waitFor(() => expect(sockets).toBe(2));
  fireEvent.contextMenu(xterm.terms[1]!.textarea);
  const clear = await screen.findByRole("menuitem", { name: "Limpar terminal" });
  expect(clear.getAttribute("aria-disabled") ?? String((clear as HTMLButtonElement).disabled)).toBe("true");
  fireEvent.click(clear);
  expect(xterm.terms[1]!.clear).not.toHaveBeenCalled();
});
