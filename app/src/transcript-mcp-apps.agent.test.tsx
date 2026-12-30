import { act, render, renderHook, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { SubagentScope } from "@/components/SubagentScope";
import { Transcript } from "@/components/Transcript";
import i18n from "@/lib/i18n";
import {
  ANY_ITEM, getActiveCompose, McpAppConversation, publishMcpAppToolResult, subscribePluginWindowOpen, useMcpAppConversation, usePluginPanel, usePluginUnseen,
} from "@/lib/mcp-apps";
import { UserSettingsContext } from "@/lib/settings-context";
import { createTranscript } from "@/lib/transcript";
import { DEFAULT_SETTINGS } from "@/lib/user-settings";
import { taskDefaults } from "@/test/fixtures";

const ts = "2026-12-01T00:00:00Z";
const board = (id: string) => JSON.stringify({ meta: { id, title: `Quadro ${id}` } });
type Event = Record<string, unknown>;
const call = (id: string, output: string, name = "quadro__get", parent?: string): Event[] => [
  { type: "tool_call", id, name, input: {}, parent },
  { type: "tool_result", id, output, is_error: false, parent },
];
const text = (words: string): Event => ({ type: "message", text: words });

beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
  vi.restoreAllMocks();
  vi.spyOn(api, "mcpAppResource").mockResolvedValue({ uri: "ui://quadro/a", mimeType: "text/html;profile=mcp-app", html: "<p>oi</p>" });
  vi.spyOn(api, "taskTools").mockResolvedValue({ skipped: [], tools: [
    { name: "quadro__get", source: "plugin:quadro", ui_uri: "ui://quadro/a" },
    { name: "mapa__show", source: "mcp:mapa", ui_uri: "ui://mapa/a" },
  ] });
});

/** Uma conversa em que os eventos chegam aos poucos. */
function conversation(options: { mcpApps?: (typeof DEFAULT_SETTINGS)["mcpApps"]; moved?: string } = {}) {
  const transcript = createTranscript();
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const events: Event[] = [{ type: "user_message", text: "oi" }];
  const ui = () => {
    const messages = transcript.update(events.map((event, i) => ({ seq: i + 1, ts, task_id: "t1", ...event })) as never);
    return (
      <QueryClientProvider client={client}>
        <UserSettingsContext value={{ ...DEFAULT_SETTINGS, mcpApps: options.mcpApps ?? "full" }}>
          <SubagentScope scope={{ list: [], rows: [], open: () => {} }} moved={options.moved}>
            <McpAppConversation value={{ projectId: "p1", compose: null }}>
              <Transcript messages={messages} running taskId="t1" />
            </McpAppConversation>
          </SubagentScope>
        </UserSettingsContext>
      </QueryClientProvider>
    );
  };
  const view = render(ui());
  return { add: (...more: Event[]) => { events.push(...more); view.rerender(ui()); } };
}
const frames = () => [...document.querySelectorAll("iframe")];
const say = (frame: HTMLIFrameElement, data: object) =>
  act(() => void window.dispatchEvent(new MessageEvent("message", { source: frame.contentWindow, data: { jsonrpc: "2.0", ...data } })));

test("o app continua o mesmo quando o agent faz as próximas chamadas", async () => {
  const chat = conversation();
  chat.add(...call("c1", board("b1")));
  const frame = await screen.findByTitle<HTMLIFrameElement>("Quadro b1");
  // A chamada sai de sozinha para um bloco, que cresce com outras, com outro quadro e com o mesmo quadro atualizado.
  chat.add({ type: "tool_call", id: "r1", name: "Read", input: { file_path: "a" } });
  expect(frames()).toEqual([frame]);
  chat.add({ type: "tool_result", id: "r1", output: "x", is_error: false }, ...call("c2", board("b2")));
  const second = await screen.findByTitle<HTMLIFrameElement>("Quadro b2");
  chat.add(...call("c3", board("b1")), text("Pronto."));
  await act(async () => {});
  expect(frames()).toEqual([frame, second]);
  expect(frame.isConnected && second.isConnected).toBe(true);
  expect(screen.queryByText(/Atualizado abaixo/)).toBeNull();
});

test("num trecho novo, o cartão desce depois de o app ser avisado, e o antigo diz onde ele está", async () => {
  const chat = conversation();
  chat.add(...call("c1", board("b1")));
  const frame = await screen.findByTitle<HTMLIFrameElement>("Quadro b1");
  const post = vi.spyOn(frame.contentWindow!, "postMessage");
  say(frame, { method: "ui/notifications/initialized" });
  chat.add(text("Agora mudo."), ...call("c2", board("b1")));
  expect(post).toHaveBeenCalledWith(expect.objectContaining({ method: "ui/resource-teardown" }), "*");
  expect(frame.isConnected).toBe(true);
  expect(screen.getByText(/Aberto acima/)).toBeTruthy();
  say(frame, { id: "av-teardown", result: {} });
  await waitFor(() => expect(frame.isConnected).toBe(false));
  expect(frames()).toHaveLength(1);
  const compact = screen.getByText(/Atualizado abaixo/);
  expect(compact.compareDocumentPosition(frames()[0]!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
});

test("com o usuário no cartão, ele não sai do lugar", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  try {
    const chat = conversation();
    chat.add(...call("c1", board("b1")));
    const frame = await screen.findByTitle<HTMLIFrameElement>("Quadro b1");
    act(() => frame.focus());
    chat.add(text("Agora mudo."), ...call("c2", board("b1")));
    await act(() => vi.advanceTimersByTimeAsync(5000));
    expect(frame.isConnected).toBe(true);
    act(() => screen.getAllByRole("button")[0]!.focus());
    await act(() => vi.advanceTimersByTimeAsync(5000));
    expect(frame.isConnected).toBe(false);
  } finally {
    vi.useRealTimers();
  }
});

test("ao abrir a conversa, só a última chamada do item mostra a interface", async () => {
  const chat = conversation();
  chat.add(...call("c1", board("b1")), text("Mudei."), ...call("c2", board("b1")));
  await screen.findByTitle("Quadro b1");
  expect(frames()).toHaveLength(1);
  expect(screen.getByText(/Atualizado abaixo/)).toBeTruthy();
  // Um na linha da antiga, outro no cartão.
  expect(screen.getAllByRole("button", { name: "Abrir no painel lateral" })).toHaveLength(2);
});

test("resultados sem item são interfaces diferentes", async () => {
  const chat = conversation();
  chat.add(...call("c1", "Paris", "mapa__show"), text("E agora Roma."), ...call("c2", "Roma", "mapa__show"));
  await waitFor(() => expect(frames()).toHaveLength(2));
  expect(screen.queryByText(/Atualizado abaixo/)).toBeNull();
});

test("a chamada de um subagente com a própria tela não tira o cartão da conversa", async () => {
  const chat = conversation({ moved: "a1" });
  chat.add(
    ...call("c1", board("b1")), text("Delego."),
    { type: "tool_call", id: "a1", name: "Agent", input: { description: "Atualizar", prompt: "x" } },
    ...call("c2", board("b1"), "quadro__get", "a1"),
  );
  await screen.findByTitle("Quadro b1");
  expect(screen.queryByText(/Atualizado abaixo/)).toBeNull();
});

test("as chamadas do cartão levam o projeto da conversa", async () => {
  const run = vi.spyOn(api, "mcpAppCall").mockResolvedValue({ content: [] });
  const chat = conversation();
  chat.add(...call("c1", board("b1")));
  say(await screen.findByTitle<HTMLIFrameElement>("Quadro b1"), { id: 1, method: "tools/call", params: { name: "list_boards" } });
  await waitFor(() => expect(run).toHaveBeenCalledWith("plugin", "quadro", "list_boards", {}, "p1"));
});

test("com a preferência desligada não há interface nem pedido do catálogo", async () => {
  const chat = conversation({ mcpApps: "off" });
  chat.add(...call("c1", board("b1")));
  await act(async () => {});
  expect(frames()).toHaveLength(0);
  expect(api.taskTools).not.toHaveBeenCalled();
});

test("o rascunho do painel é o da última conversa aberta, sem trocar quando outra se redesenha nem valer para a encerrada", async () => {
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "app", path: "/dev/app", created_at: ts }]);
  const client = new QueryClient();
  const wrapper = ({ children }: { children: React.ReactNode }) => <QueryClientProvider client={client}>{children}</QueryClientProvider>;
  const task = { ...taskDefaults, id: "t1", cwd: "/worktrees/x", origin_dir: "/dev/app/sub" } as unknown as Task;
  const open = (insert: ((text: string) => void) | null) =>
    renderHook((props: { insert: typeof insert }) => useMcpAppConversation(task, props.insert), { wrapper, initialProps: { insert } });
  const [first, latest, second] = [vi.fn(), vi.fn(), vi.fn()];
  const a = open(first);
  await waitFor(() => expect(a.result.current.projectId).toBe("p1"));
  const b = open(second);
  const value = a.result.current;
  a.rerender({ insert: latest });
  expect(a.result.current).toBe(value);
  getActiveCompose()!.insert("um");
  expect(second).toHaveBeenCalledExactlyOnceWith("um");
  b.rerender({ insert: null });
  expect(b.result.current.compose).toBeNull();
  getActiveCompose()!.insert("dois");
  expect(latest).toHaveBeenCalledExactlyOnceWith("dois");
  expect(first).not.toHaveBeenCalled();
  a.unmount();
  expect(getActiveCompose()).toBeNull();
});

/** O plugin do quadro com janela própria, e a conexão, que não tem. */
const withWindow = () => vi.spyOn(api, "plugins").mockResolvedValue([
  { id: "quadro", status: "enabled", actions: [{ id: "tela", label: "Quadros", location: "screen", window: true }] },
] as never);

test("em uma linha: uma por item e resposta, com a contagem, e a interface da conexão continua na conversa", async () => {
  withWindow();
  const opened = vi.fn();
  const stop = subscribePluginWindowOpen(opened);
  const chat = conversation({ mcpApps: "line" });
  chat.add(...call("c1", board("b1")), ...call("c2", board("b1")), text("Outro."), ...call("c3", board("b2")), text("Volto."), ...call("c4", board("b1")));
  await waitFor(() => expect(screen.getAllByText("Quadro b1")).toHaveLength(1));
  expect(screen.getByText("3 ações")).toBeTruthy();
  expect(screen.getByText("1 ação")).toBeTruthy();
  expect(frames()).toHaveLength(0);
  screen.getByRole("button", { name: "Abrir: Quadro b1" }).click();
  expect(opened).toHaveBeenCalledExactlyOnceWith("quadro");
  stop();
  chat.add(...call("c5", "Paris", "mapa__show"));
  await waitFor(() => expect(frames()).toHaveLength(1));
});

test("em uma linha, o plugin sem janela própria mostra a interface na conversa", async () => {
  vi.spyOn(api, "plugins").mockResolvedValue([{ id: "quadro", status: "enabled", actions: [] }] as never);
  const chat = conversation({ mcpApps: "line" });
  chat.add(...call("c1", board("b1")));
  await screen.findByTitle("Quadro b1");
});

test("a linha diz se o item já está no painel, e o plugin mexido com o painel fechado ganha a marca até ele abrir", async () => {
  withWindow();
  const chat = conversation({ mcpApps: "line" });
  chat.add(...call("c1", board("b1")));
  await screen.findByRole("button", { name: "Abrir: Quadro b1" });
  const mark = renderHook(() => usePluginUnseen("quadro"));
  expect(mark.result.current).toBe(false);
  act(() => publishMcpAppToolResult("t1", "quadro__get", {}, board("b1"), [{ name: "quadro__get", source: "plugin:quadro", ui_uri: "ui://quadro/a" }]));
  expect(mark.result.current).toBe(true);
  const panel = renderHook((props: { item?: string }) => usePluginPanel("quadro", props.item), { initialProps: { item: "b2" as string } });
  expect(mark.result.current).toBe(false);
  expect(screen.getByRole("button", { name: "Ver: Quadro b1" })).toBeTruthy();
  for (const item of ["b1", ANY_ITEM]) {
    panel.rerender({ item });
    expect(screen.queryByRole("button", { name: /Quadro b1/ })).toBeNull();
    expect(screen.getByText("1 ação · no painel")).toBeTruthy();
  }
  panel.unmount();
  expect(screen.getByRole("button", { name: "Abrir: Quadro b1" })).toBeTruthy();
});
