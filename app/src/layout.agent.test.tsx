import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Project, type Task } from "@/api";
import { TitleTooltip } from "@/components/TitleTooltip";
import { readHomeLayout } from "@/lib/layout";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const project: Project = { id: "p1", name: "projeto", path: "/home/dev/projeto", created_at: "2026-11-24T00:00:00Z" };
const task: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "faça algo",
  cwd: project.path,
  role: "implementador",
  model: null,
  autonomy: "full",
  status: "completed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:00:05Z",
  exit_code: 0,
  session_id: null,
  cost_usd: null,
  summary: "Feito.",
  retry_of: null,
  turns: 1,
};

class FakeSocket {
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
}

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "repoStatus").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
});

afterEach(() => vi.unstubAllGlobals());

function renderApp(path = "/") {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

const savedHome = () => readHomeLayout(JSON.parse(localStorage.getItem("av.layout.home") ?? "null"));

/** O jsdom não mede nada; o Resizable precisa de um tamanho para calcular o layout. */
function measureLayout() {
  const rect = { x: 0, y: 0, top: 0, left: 0, right: 1200, bottom: 800, width: 1200, height: 800, toJSON() {} };
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue(rect as DOMRect);
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(private callback: ResizeObserverCallback) {}
      observe(target: Element) {
        const size = [{ inlineSize: 1200, blockSize: 800 }];
        const entry = { target, contentRect: rect, borderBoxSize: size, contentBoxSize: size };
        this.callback([entry as unknown as ResizeObserverEntry], this as unknown as ResizeObserver);
      }
      unobserve() {}
      disconnect() {}
    },
  );
}

test("a lateral recolhe e volta pelo botão da faixa, e tem alça para redimensionar", async () => {
  measureLayout();
  renderApp();
  await screen.findByRole("heading", { name: "Visão geral" });
  expect(screen.getByRole("separator", { name: "Redimensionar Projetos" })).toBeTruthy();
  const toggle = screen.getByRole("button", { name: "Projetos" });
  expect(toggle.getAttribute("aria-pressed")).toBe("true");
  fireEvent.click(toggle);
  await waitFor(() => expect(toggle.getAttribute("aria-pressed")).toBe("false"));
  // Escondida, a janela sai da tela (e do foco), e a escolha fica salva.
  await waitFor(() => expect(screen.queryByRole("complementary", { name: "Projetos" })).toBeNull());
  expect(screen.queryByRole("separator", { name: "Redimensionar Projetos" })).toBeNull();
  expect(JSON.parse(localStorage.getItem("av.layout.windows")!).visible.left).toBeNull();
  // A tela atual continua a mesma (não remonta) e o cabeçalho segue sem botão duplicado.
  expect(screen.getByRole("heading", { name: "Visão geral" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Mostrar lateral" })).toBeNull();
  expect(screen.getByRole("button", { name: "Espaço de trabalho · Todos os projetos" })).toBeTruthy();
  fireEvent.click(toggle);
  expect(await screen.findByRole("complementary", { name: "Projetos" })).toBeTruthy();
  await waitFor(() => expect(toggle.getAttribute("aria-pressed")).toBe("true"));
});

test("sem as faixas, o cabeçalho tem o botão que esconde e mostra a lateral", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", toolWindowStripes: false }));
  measureLayout();
  renderApp();
  await screen.findByRole("heading", { name: "Visão geral" });
  expect(screen.queryByRole("button", { name: "Projetos" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Esconder lateral" }));
  await waitFor(() => expect(screen.queryByRole("complementary", { name: "Projetos" })).toBeNull());
  fireEvent.click(await screen.findByRole("button", { name: "Mostrar lateral" }));
  expect(await screen.findByRole("complementary", { name: "Projetos" })).toBeTruthy();
});

test("o cabeçalho mantém nome acessível nos controles que perdem o rótulo em telas menores", async () => {
  renderApp();
  await screen.findByRole("heading", { name: "Visão geral" });
  const banner = screen.getAllByRole("banner")[0]!;
  const header = within(banner);
  // O estado da conexão continua no texto (escondido só visualmente) e na dica.
  const online = await header.findByText("conectado");
  expect(online.parentElement!.className).toContain("sr-only");
  expect(online.parentElement!.title).toContain("conectado");
  expect(online.parentElement!.title).toContain("Daemon em");
  // O que as faixas já abrem não se repete no topo; a documentação fica no pé da direita.
  for (const name of ["Chats e terminais em tela cheia", /^Atividade/, "Documentação", /^Não perturbe/]) expect(header.queryByRole("button", { name })).toBeNull();
  expect(screen.getByRole("button", { name: "Documentação" })).toBeTruthy();
  expect(header.queryByRole("button", { name: "Mostrar ou esconder o painel" })).toBeNull();
  expect(header.getByRole("button", { name: /Buscar|paleta/i })).toBeTruthy();
  expect(header.getByRole("button", { name: "Novo trabalho" })).toBeTruthy();
  expect(header.getByRole("navigation", { name: /./ })).toBeTruthy();
  // Com a barra de abas, a linha única só começa quando sobra largura para ela; antes, as abas têm linha própria
  // (e o "+" sozinho, sem abas, não ocupa uma).
  expect(banner.className).toContain("min-[1920px]:flex-nowrap");
  expect(banner.className).not.toContain("lg:flex-nowrap");
  const tabs = banner.querySelector("[data-workbench-tabs]")!;
  expect(tabs.className).not.toContain("w-full");
  expect(tabs.className).toContain("min-[1920px]:flex-1");
});

test("com uma aba aberta, a barra de abas ganha uma linha própria em janelas menores", async () => {
  localStorage.setItem("av.workbenchTabs", JSON.stringify({ tabs: [{ key: "/tasks", href: "/tasks" }], activeKey: null }));
  renderApp();
  await screen.findByRole("heading", { name: "Visão geral" });
  const tabs = screen.getAllByRole("banner")[0]!.querySelector("[data-workbench-tabs]")!;
  expect(tabs.className).toContain("order-last w-full");
});

test("os detalhes da tarefa recolhem e a escolha vale para as próximas", async () => {
  renderApp(`/tasks/${task.id}`);
  await screen.findByRole("heading", { name: "faça algo" });
  const details = screen.getByRole("complementary", { name: "Detalhes da conversa" });
  expect(await within(details).findByText("Diretório")).toBeTruthy();
  const toggle = screen.getByRole("button", { name: "Ocultar detalhes" });
  expect(toggle.getAttribute("aria-expanded")).toBe("true");
  fireEvent.click(toggle);
  expect(screen.queryByRole("complementary", { name: "Detalhes da conversa" })).toBeNull();
  const show = screen.getByRole("button", { name: "Mostrar detalhes" });
  expect(show.getAttribute("aria-expanded")).toBe("false");
  expect(JSON.parse(localStorage.getItem("av.settings")!).detailsOpen).toBe(false);
  // O painel lateral também fecha pelo próprio botão e devolve o foco ao botão do cabeçalho.
  fireEvent.click(show);
  fireEvent.click(within(screen.getByRole("complementary", { name: "Detalhes da conversa" })).getByRole("button", { name: "Fechar detalhes" }));
  expect(screen.queryByRole("complementary", { name: "Detalhes da conversa" })).toBeNull();
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Mostrar detalhes" }));
});

test("a tarefa criada por um plugin mostra a origem nos detalhes", async () => {
  vi.spyOn(api, "task").mockResolvedValue({ ...task, meta: { "workflow.by": "plugin", "workflow.etapa": "2" } });
  renderApp(`/tasks/${task.id}`);
  await screen.findByRole("heading", { name: "faça algo" });
  const details = screen.getByRole("complementary", { name: "Detalhes da conversa" });
  expect(await within(details).findByText("Criada por")).toBeTruthy();
  expect(within(details).getByText("Plugin workflow")).toBeTruthy();
});

test("personalizar a visão geral esconde, move pelo teclado e restaura os blocos", async () => {
  vi.spyOn(api, "agents").mockResolvedValue([{ kind: "codex", binary: "codex", label: "", available: false, path: null }]);
  renderApp();
  await screen.findByRole("heading", { name: "Visão geral" });
  expect(screen.getByRole("region", { name: "Agora" })).toBeTruthy();
  expect(screen.queryByRole("region", { name: "Repositórios" })).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "Personalizar" }));
  const editor = within(await screen.findByRole("group", { name: "Layout da visão geral" }));
  const zone = (name: string) => within(editor.getByRole("list", { name }));
  expect(zone("Topo").getAllByRole("listitem").map((item) => item.textContent)).toEqual(["Em que vamos trabalhar?", "Resumo do trabalho"]);
  expect(zone("Coluna lateral").getAllByRole("listitem")).toHaveLength(6);
  expect(zone("Coluna lateral").getByText("Repositórios")).toBeTruthy();

  // Esconder Agora.
  fireEvent.click(editor.getByRole("button", { name: "Mostrar Agora" }));
  expect(editor.getByRole("button", { name: "Mostrar Agora" }).getAttribute("aria-pressed")).toBe("false");
  expect(savedHome().hidden).toEqual(["now"]);

  // Agents para a coluna principal: Espaço pega, seta para a esquerda muda de área, Espaço solta.
  const agents = zone("Coluna lateral").getByText("Agents").closest<HTMLElement>("[role=listitem]")!;
  agents.focus();
  fireEvent.keyDown(agents, { key: " " });
  fireEvent.keyDown(agents, { key: "ArrowLeft" });
  // O bloco muda de lista e é remontado; o foco volta para ele logo depois.
  await waitFor(() => expect(document.activeElement?.textContent).toBe("Agents"));
  fireEvent.keyDown(document.activeElement!, { key: " " });
  await waitFor(() => expect(savedHome().zones.main).toContain("agents"));
  expect(savedHome().zones.side).toEqual(["bots", "repoStatus", "limits", "commsPending", "agentStats"]);

  fireEvent.click(screen.getByRole("button", { name: "Concluir" }));
  await screen.findByRole("region", { name: "Agents" });
  expect(screen.queryByRole("region", { name: "Agora" })).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "Personalizar" }));
  fireEvent.click(await screen.findByRole("button", { name: "Restaurar padrão" }));
  fireEvent.click(screen.getByRole("button", { name: "Concluir" }));
  expect(await screen.findByRole("region", { name: "Agora" })).toBeTruthy();
  expect(localStorage.getItem("av.layout.home")).toBe("null");
});

test("o layout salvo é conferido: ignora o que não conhece e repõe blocos que faltam", () => {
  const layout = readHomeLayout({ zones: { top: ["agents", "x", "agents"], side: ["limits"] }, hidden: ["stats", "y"] });
  expect(layout.zones.top).toEqual(["agents", "chat", "overview"]);
  expect(layout.zones.main).toEqual(["now", "recent"]);
  expect(layout.zones.side).toEqual(["limits", "bots", "repoStatus", "commsPending", "agentStats"]);
  expect(layout.hidden).toEqual([]);
  expect(readHomeLayout("lixo").zones.top).toEqual(["chat", "overview"]);
});

test("o cartão autorizado entra na lateral, respeita posição e visibilidade e sai quando revogado", () => {
  const id = "plugin.todo/today";
  expect(readHomeLayout(null, [id]).zones.side[0]).toBe(id);
  const saved = { zones: { main: [id] }, hidden: [id] };
  expect(readHomeLayout(saved, [id]).hidden).toEqual([id]);
  expect(readHomeLayout(saved, [id]).zones.main[0]).toBe(id);
  expect(readHomeLayout(saved)).toEqual(readHomeLayout(null));
});

test("trocar de espaço no topo atualiza a atividade e mantém o recolhimento junto dos projetos", async () => {
  vi.spyOn(api, "workspaces").mockResolvedValue([{
    id: "loja", name: "Loja", projects: [project.id], primary_for: [], revision: 1,
    instructions: "", connections: [], skills: [], shared_folders: false, paused: false, defaults: {},
  }]);
  vi.mocked(api.taskCounts).mockImplementation(async filter => ({
    ...taskCountsDefaults, running: filter?.project === "workspace:loja" ? 2 : 0,
  }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: /Espaço de trabalho · Todos/ }));
  fireEvent.click(await screen.findByRole("button", { name: "Loja 1" }));
  fireEvent.click(await screen.findByRole("button", { name: "Recolher espaço" }));
  fireEvent.click(screen.getByRole("button", { name: "Expandir espaço" }));
  fireEvent.click(await screen.findByRole("button", { name: "Atividade: 2 itens rodando" }));
  const summary = within(await screen.findByRole("region", { name: "Atividade" }));
  fireEvent.click(summary.getByRole("link", { name: "Executando 2" }));
  await screen.findByRole("table");
  expect(api.tasks).toHaveBeenCalledWith(expect.any(Number), undefined, { project: "workspace:loja" });
});

test("o hover mostra uma única dica do tema e preserva mudanças de título", async () => {
  render(<><TitleTooltip /><button title="Abrir painel">Painel</button></>);
  const button = screen.getByRole("button", { name: "Painel" });
  fireEvent.pointerOver(button);
  expect((await screen.findByRole("tooltip")).textContent).toBe("Abrir painel");
  expect(button.title).toBe("");
  fireEvent.pointerOut(button);
  expect(button.title).toBe("Abrir painel");
  fireEvent.pointerOver(button);
  await waitFor(() => expect(button.title).toBe(""));
  button.title = "Fechar painel";
  fireEvent.pointerOut(button);
  expect(button.title).toBe("Fechar painel");
});
