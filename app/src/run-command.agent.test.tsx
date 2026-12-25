import { StrictMode } from "react";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, test, vi, type MockInstance } from "vitest";
import { ToastRegion } from "@ui-sdk/react/toast";
import { api, type TerminalInfo } from "@/api";
import { Markdown } from "@/components/Content";
import { Transcript } from "@/components/Transcript";
import i18n from "@/lib/i18n";
import { panel, usePanel } from "@/lib/bottom-panel";
import { createTranscript, type TranscriptMessage } from "@/lib/transcript";

const folder = "/w/1/app";
const terminal: TerminalInfo = { id: "t1", agent: null, cwd: folder, session_id: null, exit_code: null, task_id: null };
const NAME = "Executar no terminal";

const answer = (text: string) => createTranscript().update([{ seq: 1, ts: "2026-12-01T00:00:00Z", type: "message", text }]);
const fence = (language: string, code: string) => `\`\`\`${language}\n${code}\n\`\`\``;

function PanelTabs() {
  const { tabs, active } = usePanel();
  return <output aria-label="abas">{tabs.map((tab) => `${tab.kind === "terminal" ? tab.terminalId : tab.kind}${tab.id === active ? "*" : ""}`).join()}</output>;
}

const view = (messages: TranscriptMessage[], props: Partial<Parameters<typeof Transcript>[0]> = {}) => (
  <StrictMode>
    <QueryClientProvider client={new QueryClient()}>
      <Transcript messages={messages} running={false} runDir={folder} {...props} />
      <PanelTabs />
      <ToastRegion />
    </QueryClientProvider>
  </StrictMode>
);

const buttons = () => screen.queryAllByRole<HTMLButtonElement>("button", { name: NAME });
let open: MockInstance<typeof api.runInTerminal>;

beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
  open = vi.spyOn(api, "runInTerminal").mockResolvedValue(terminal);
});

test("um clique mostra a aba do terminal usado e manda o texto exato, na pasta de execução, e nada roda antes dele", async () => {
  const code = "# instala\ncd \"minha pasta\" && echo '$HOME'\ncat <<'EOF'\n\tação 🚀\nEOF\n$ ls";
  const { rerender } = render(view(answer(fence("bash", code))));
  const button = await screen.findByRole<HTMLButtonElement>("button", { name: NAME });
  expect(button.title).toBe(`${NAME}, em ${folder}`);
  expect(screen.getByRole("button", { name: "Copiar código" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Baixar arquivo" })).toBeTruthy();
  rerender(view(answer(fence("bash", code))));
  expect(open).not.toHaveBeenCalled();

  fireEvent.click(await screen.findByRole("button", { name: NAME }));
  await waitFor(() => expect(screen.getByLabelText("abas").textContent).toBe("t1*"));
  expect(open.mock.calls).toEqual([[{ cwd: folder, command: `${code}\n`, terminals: [], cols: 120, rows: 24 }]]);
});

test("prefere a aba ativa e depois o último terminal da conversa, sem repetir a aba", async () => {
  render(view(answer(fence("bash", "ls")), { taskId: "conversa-1" }));
  const button = await screen.findByRole("button", { name: NAME });
  const click = async (times: number) => {
    await waitFor(() => expect(button.getAttribute("aria-busy")).toBeNull());
    fireEvent.click(button);
    await waitFor(() => expect(open).toHaveBeenCalledTimes(times));
    return open.mock.calls[times - 1]![0].terminals;
  };
  expect(await click(1)).toEqual([]);
  expect(await click(2)).toEqual(["t1"]);
  await waitFor(() => expect(button.getAttribute("aria-busy")).toBeNull());
  act(() => panel.openTerminal("outro"));
  expect(await click(3)).toEqual(["outro", "t1"]);
  await waitFor(() => expect(screen.getByLabelText("abas").textContent).toBe("t1*,outro"));
  act(() => panel.newChat());
  await waitFor(() => expect(button.getAttribute("aria-busy")).toBeNull());
  expect(await click(4)).toEqual(["t1"]);
});

test("só aparece em bloco cercado de shell, com a pasta conhecida", async () => {
  const text = ["bash", "sh", "zsh", "shell", "shellscript", "python", "text", "", "powershell", "mermaid"]
    .map((language) => fence(language, `linha ${language}`)).join("\n\n") + "\n\nrode `ls -la` agora";
  const { unmount } = render(view(answer(text)));
  await waitFor(() => expect(buttons()).toHaveLength(5));
  unmount();
  render(view(answer(text), { runDir: undefined }));
  await screen.findByText("linha bash");
  expect(buttons()).toHaveLength(0);
});

test("os blocos do PowerShell ganham o botão quando ele é o shell do daemon", async () => {
  vi.spyOn(api, "system").mockResolvedValue({ shell_kind: "powershell" } as Awaited<ReturnType<typeof api.system>>);
  render(view(answer([fence("powershell", "Get-Date"), fence("bat", "dir")].join("\n\n"))));
  await waitFor(() => expect(buttons()).toHaveLength(1));
});

test("o pedido do usuário, os itens encaixados e o Markdown de fora da conversa não têm o botão", async () => {
  const messages = createTranscript().update([
    { seq: 1, ts: "2026-12-01T00:00:00Z", type: "user_message", text: fence("bash", "echo pedido") },
    { seq: 2, ts: "2026-12-01T00:00:01Z", type: "message", text: "resposta" },
  ] as Parameters<ReturnType<typeof createTranscript>["update"]>[0]);
  render(<>{view(messages, { extras: [{ key: "x", at: "2026-12-01T00:00:02Z", node: <Markdown text={fence("bash", "echo extra")} /> }] })}<Markdown text={fence("bash", "echo docs")} /></>);
  await screen.findByText("echo docs");
  await screen.findByText("resposta");
  expect(buttons()).toHaveLength(0);
});

test.each([true, false])("com a cerca aberta não executa, e o bloco já fechado sim (animação: %s)", async (animateNew) => {
  const partial = `${fence("bash", "echo pronto")}\n\n\`\`\`bash\nrm -rf ./build`;
  const { rerender } = render(view(answer(partial), { running: true, animateNew }));
  await waitFor(() => expect(buttons()).toHaveLength(2));
  expect(buttons().map((b) => b.disabled)).toEqual([false, true]);
  fireEvent.click(buttons()[1]!);
  expect(open).not.toHaveBeenCalled();
  rerender(view(answer(`${partial}/cache\n\`\`\``), { animateNew }));
  await waitFor(() => expect(buttons().map((b) => b.disabled)).toEqual([false, false]));
  fireEvent.click(buttons()[1]!);
  await waitFor(() => expect(open.mock.calls[0]![0].command).toBe("rm -rf ./build/cache\n"));
});

test("clique duplo faz um pedido só, com o botão ocupado enquanto abre", async () => {
  let finish = (_: TerminalInfo) => {};
  open.mockImplementation(() => new Promise((resolve) => { finish = resolve; }));
  render(view(answer(fence("sh", "npm test"))));
  const button = await screen.findByRole("button", { name: NAME });
  fireEvent.click(button);
  fireEvent.click(button);
  await waitFor(() => expect(button.getAttribute("aria-busy")).toBe("true"));
  fireEvent.click(button);
  expect(open).toHaveBeenCalledOnce();
  finish(terminal);
  // O segundo clique de um duplo ainda não vale logo depois da resposta.
  await waitFor(() => expect(screen.getByLabelText("abas").textContent).toBe("t1*"));
  fireEvent.click(button);
  expect(open).toHaveBeenCalledOnce();
  await waitFor(() => expect(button.getAttribute("aria-busy")).toBeNull());
});

test("recusa o texto que engana e diz por quê", async () => {
  render(view(answer(fence("bash", "echo seguro \u202E# fr- mr"))));
  fireEvent.click(await screen.findByRole("button", { name: NAME }));
  expect(await screen.findByText("O comando não foi executado")).toBeTruthy();
  expect(screen.getByText(/U\+202E/)).toBeTruthy();
  expect(open).not.toHaveBeenCalled();
});

test("a recusa do daemon mostra o aviso de erro e não abre aba", async () => {
  open.mockRejectedValue(new Error("o terminal só abre em pastas de projetos ou de tarefas"));
  render(view(answer(fence("bash", "ls"))));
  const button = await screen.findByRole("button", { name: NAME });
  fireEvent.click(button);
  expect(await screen.findByText("Não deu para abrir o terminal")).toBeTruthy();
  expect(screen.getByText("o terminal só abre em pastas de projetos ou de tarefas")).toBeTruthy();
  expect(within(screen.getByLabelText("abas")).queryByText(/t1/)).toBeNull();
  await waitFor(() => expect(button.getAttribute("aria-busy")).toBeNull());
});

test("o painel e o botão aparecem na mesma resposta", async () => {
  const add = (path: string, value: unknown) => JSON.stringify({ op: "add", path, value });
  const spec = [
    add("/root", "r"),
    add("/elements/r", { type: "Stack", props: {}, children: ["t"] }),
    add("/elements/t", { type: "Text", props: { text: "dentro do painel" }, children: [] }),
  ].join("\n");
  render(view(answer(`${fence("spec", spec)}\n\n${fence("bash", "ls")}`), { taskId: "conversa-2" }));
  expect((await screen.findByText("dentro do painel")).closest("pre")).toBeNull();
  await waitFor(() => expect(buttons()).toHaveLength(1));
});
