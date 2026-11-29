import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task, type TerminalInfo } from "@/api";
import { panel } from "@/lib/bottom-panel";
import { createAppRouter } from "@/router";
import { taskDefaults } from "@/test/fixtures";

// O xterm não roda no jsdom: a tela do terminal vira um marcador com o rótulo.
vi.mock("@/components/TerminalView", () => ({
  TerminalScreen: ({ label }: { label: string }) => <div role="img" aria-label={label} />,
  TerminalPage: () => null,
}));

const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };

const chat: Task = { ...taskDefaults,
  id: "c0ffee00-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "Onde fica a autenticação?",
  cwd: project.path,
  role: null,
  model: null,
  autonomy: "read_only",
  status: "completed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:00:10Z",
  exit_code: 0,
  session_id: "s1",
  cost_usd: 0.02,
  summary: "Em src/auth.",
  retry_of: null,
  turns: 1,
  chat: true,
};

afterEach(() => {
  localStorage.clear();
  panel.reload();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function setup() {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: null, available: false },
  ]);
  vi.spyOn(api, "task").mockResolvedValue(chat);
  vi.spyOn(api, "events").mockResolvedValue([
    { type: "user_message", text: chat.prompt, task_id: chat.id, seq: 1, ts: chat.created_at },
    { type: "message", text: "Em src/auth.", task_id: chat.id, seq: 2, ts: chat.created_at },
  ]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/"] }))} />
    </QueryClientProvider>,
  );
}

const openPanel = async () => {
  fireEvent.click(await screen.findByRole("button", { name: "Mostrar ou esconder o painel" }));
  return screen.findByRole("region", { name: "Painel" });
};

test("um chat solto começa com a autonomia padrão, fica fora da lateral e pode virar tarefa", async () => {
  setup();
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  const promote = vi.spyOn(api, "promoteChat").mockResolvedValue({ ...chat, chat: false });
  const region = await openPanel();
  expect(within(region).getByText(/Chats e terminais que não pertencem/)).toBeTruthy();

  fireEvent.click(within(region).getByRole("button", { name: "Novo chat" }));
  const form = await within(region).findByRole("form", { name: "Novo chat" });
  fireEvent.input(within(form).getByRole("textbox", { name: "Mensagem" }), { target: { value: chat.prompt } });
  await waitFor(() => expect(within(form).getByRole("combobox", { name: "Pasta" }).textContent).toContain("meu app"));
  fireEvent.click(within(form).getByRole("button", { name: "Enviar" }));

  await waitFor(() =>
    expect(submit).toHaveBeenCalledWith({
      agent: "claude_code",
      prompt: chat.prompt,
      cwd: project.path,
      autonomy: "edit",
      chat: true,
    }),
  );
  expect(await within(region).findByRole("tab", { name: /Onde fica a autenticação\?/ })).toBeTruthy();
  expect(await within(region).findByText("Em src/auth.")).toBeTruthy();
  // Fora do painel, o chat não entra na lista de tarefas.
  const sidebar = screen.getByRole("complementary", { name: "Projetos" });
  expect(within(sidebar).queryByText(chat.prompt)).toBeNull();

  fireEvent.click(within(region).getByRole("button", { name: "Virar tarefa" }));
  await waitFor(() => expect(promote).toHaveBeenCalledWith(chat.id));
  expect(await within(region).findByText("no quadro")).toBeTruthy();

  // O painel e as abas voltam depois de esconder e mostrar.
  fireEvent.click(within(region).getByRole("button", { name: "Esconder painel" }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Painel" })).toBeNull());
  const again = await openPanel();
  expect(await within(again).findByRole("tab", { name: /Onde fica a autenticação\?/ })).toBeTruthy();
});

test("a primeira mensagem do chat leva imagem e o histórico traz os pedidos dos chats recentes", async () => {
  setup();
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => (filter?.chat ? [{ ...chat, id: "antigo", prompt: "pedido antigo" }] : []));
  const upload = vi.spyOn(api, "uploadPendingAttachment").mockResolvedValue({ name: "abc.png", path: "/dados/pending/abc.png", mime: "image/png" });
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  const region = await openPanel();
  fireEvent.click(within(region).getByRole("button", { name: "Novo chat" }));
  const form = await within(region).findByRole("form", { name: "Novo chat" });
  const field = within(form).getByRole("textbox", { name: "Mensagem" }) as HTMLTextAreaElement;
  await waitFor(() => {
    fireEvent.keyDown(field, { key: "ArrowUp" });
    expect(field.value).toBe("pedido antigo");
  });
  fireEvent.keyDown(field, { key: "ArrowDown" });

  const image = new File(["x"], "tela.png", { type: "image/png" });
  fireEvent.change(form.querySelector<HTMLInputElement>('input[type="file"]')!, { target: { files: [image] } });
  await waitFor(() => expect(upload).toHaveBeenCalledWith(image));
  expect(await within(form).findByRole("button", { name: "Tirar tela.png" })).toBeTruthy();
  fireEvent.input(field, { target: { value: "o que tem na tela?" } });
  await waitFor(() => expect(within(form).getByRole("combobox", { name: "Pasta" }).textContent).toContain("meu app"));
  fireEvent.click(within(form).getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({
    prompt: "o que tem na tela?",
    chat: true,
    attachments: ["abc.png"],
  })));
});

test("com autonomia total na preferência o chat novo avisa e envia com ela", async () => {
  setup();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", autonomy: "full" }));
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  const region = await openPanel();
  fireEvent.click(within(region).getByRole("button", { name: "Novo chat" }));
  const form = await within(region).findByRole("form", { name: "Novo chat" });
  expect(await within(form).findByText("Sem sandbox nem aprovações. Use com cuidado.")).toBeTruthy();
  fireEvent.input(within(form).getByRole("textbox", { name: "Mensagem" }), { target: { value: chat.prompt } });
  await waitFor(() => expect(within(form).getByRole("combobox", { name: "Pasta" }).textContent).toContain("meu app"));
  fireEvent.click(within(form).getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ autonomy: "full", chat: true })));
});

test("o terminal solto abre um shell na pasta do projeto e fechar a aba encerra o processo", async () => {
  setup();
  const shell: TerminalInfo = { id: "t1", agent: null, cwd: project.path, session_id: null, exit_code: null, task_id: null };
  let open: TerminalInfo[] = [];
  vi.spyOn(api, "terminals").mockImplementation(async () => open);
  const openTerminal = vi.spyOn(api, "openTerminal").mockImplementation(async () => {
    open = [shell];
    return shell;
  });
  const close = vi.spyOn(api, "closeTerminal").mockResolvedValue(undefined);
  const region = await openPanel();

  fireEvent.click(within(region).getByRole("button", { name: "Novo terminal ou chat" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Terminal" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "meu app" }));

  await waitFor(() =>
    expect(openTerminal).toHaveBeenCalledWith({ agent: null, cwd: project.path, session_id: null, cols: 120, rows: 24 }),
  );
  expect(await within(region).findByRole("tab", { name: "Terminal · meu app" })).toBeTruthy();
  expect(await within(region).findByRole("img", { name: "Terminal" })).toBeTruthy();

  fireEvent.click(within(region).getByRole("button", { name: "Fechar aba" }));
  await waitFor(() => expect(close).toHaveBeenCalledWith("t1"));
  // Sem abas, o painel se esconde.
  await waitFor(() => expect(screen.queryByRole("region", { name: "Painel" })).toBeNull());
});

test("Ctrl+J abre e fecha o painel", async () => {
  setup();
  await screen.findByRole("button", { name: "Mostrar ou esconder o painel" });
  fireEvent.keyDown(window, { key: "j", ctrlKey: true });
  expect(await screen.findByRole("region", { name: "Painel" })).toBeTruthy();
  fireEvent.keyDown(window, { key: "j", ctrlKey: true });
  await waitFor(() => expect(screen.queryByRole("region", { name: "Painel" })).toBeNull());
});

test("o botão do cabeçalho abre o painel na janela toda e fecha no segundo clique", async () => {
  setup();
  const fullscreen = await screen.findByRole("button", { name: "Chats e terminais em tela cheia" });
  fireEvent.click(fullscreen);
  const region = await screen.findByRole("region", { name: "Painel" });
  expect(fullscreen.getAttribute("aria-pressed")).toBe("true");
  // A lateral de projetos continua; o painel toma o lugar da tela atual, que fica escondida.
  expect(screen.getByRole("complementary", { name: "Projetos" }).closest("[inert]")).toBeNull();
  expect(screen.queryByRole("region", { name: "Resumo" })).toBeNull();
  expect(screen.getByRole("region", { name: "Resumo", hidden: true }).closest("[hidden]")).not.toBeNull();

  // Volta para a barra embaixo e de novo para a janela toda.
  fireEvent.click(within(region).getByRole("button", { name: "Voltar para o painel embaixo" }));
  const docked = await screen.findByRole("region", { name: "Painel" });
  expect(within(docked).getByRole("button", { name: "Ocupar a janela" })).toBeTruthy();
  expect(screen.getByRole("region", { name: "Resumo" })).toBeTruthy();
  expect(fullscreen.getAttribute("aria-pressed")).toBe("false");
  fireEvent.click(within(docked).getByRole("button", { name: "Ocupar a janela" }));
  expect(await screen.findByRole("button", { name: "Voltar para o painel embaixo" })).toBeTruthy();

  fireEvent.click(fullscreen);
  await waitFor(() => expect(screen.queryByRole("region", { name: "Painel" })).toBeNull());
  // Fechar pela tela cheia não deixa o Ctrl+J abrir de novo nela.
  fireEvent.keyDown(window, { key: "j", ctrlKey: true });
  const again = await screen.findByRole("region", { name: "Painel" });
  expect(within(again).getByRole("button", { name: "Ocupar a janela" })).toBeTruthy();
});
