import { chooseMore } from "@/test/task-actions";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type Project, type Task } from "@/api";
import { SIDEBAR_PAGE } from "@/components/ProjectSidebar";
import { TASK_PAGE } from "@/lib/daemon";
import { resetSidebarState } from "@/lib/sidebar-state";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const project: Project = { id: "p1", name: "app", path: "/home/dev/app", created_at: "2026-11-24T00:00:00Z" };

function makeTask(i: number): Task {
  return { ...taskDefaults,
    id: `t${String(i).padStart(3, "0")}`,
    agent: "claude_code",
    prompt: `tarefa ${i}`,
    cwd: project.path,
    role: `função ${i}`,
    model: null,
    autonomy: "full",
    status: "completed",
    created_at: new Date(Date.UTC(2026, 10, 24, 0, 0, 0) - i * 1000).toISOString(),
    started_at: null,
    finished_at: null,
    exit_code: 0,
    session_id: null,
    cost_usd: null,
    summary: null,
    retry_of: null,
    turns: 1,
  };
}

let approve = false;
const agent = createAgent({ allow: (step) => !step.confirm || approve });

beforeEach(() => {
  // Os testes abrem o painel de arquivos pelo botão; o padrão (aberto) tem teste próprio.
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  approve = false;
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp(path = "/") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

test("sem projetos, não lê sessões nem deixa delegar até o usuário adicionar um", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  const projects = vi.spyOn(api, "projects").mockResolvedValue([]);
  const add = vi.spyOn(api, "addProject").mockImplementation(async (path) => {
    if (path === "/nao/existe") throw new ApiError("diretório não existe: /nao/existe", 400);
    projects.mockResolvedValue([project]);
    return project;
  });
  const sessions = vi.spyOn(api, "sessions");
  // No desktop, o diálogo oferece o seletor de pasta nativo.
  vi.stubGlobal("__TAURI__", { core: { invoke: vi.fn() } });
  // Com o assistente de configuração dispensado, a tela vazia é a de sempre.
  localStorage.setItem("av.setup", JSON.stringify({ status: "dismissed" }));
  renderApp();

  await screen.findByRole("heading", { name: "Adicione seu primeiro projeto" });
  await screen.findByText("conectado");
  expect(screen.getByRole("button", { name: "Novo trabalho" })).toHaveProperty("disabled", true);
  expect(sessions).not.toHaveBeenCalled();

  {
    const opened = await agent.act({ steps: [{ ref: "Adicionar projeto", action: "press" }] });
    expect(opened.ok, opened.error?.message).toBe(true);
  }
  const dialog = within(await screen.findByRole("dialog", { name: "Adicionar projeto" }));
  expect(dialog.getByRole("button", { name: /Escolher pasta/ })).toBeTruthy();
  for (const path of ["/nao/existe", project.path]) {
    for (const step of [
      { ref: "Diretório do projeto", action: "setValue", args: [path] },
      { ref: "Salvar projeto", action: "press" },
    ] satisfies Parameters<typeof agent.act>[0]["steps"]) {
      {
        const result = await agent.act({ steps: [step] });
        expect(result.ok, result.error?.message).toBe(true);
      }
    }
    if (path === "/nao/existe") expect(await dialog.findByText(/diretório não existe/)).toBeTruthy();
  }
  expect(add).toHaveBeenLastCalledWith(project.path);
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Adicionar projeto" })).toBeNull());
  await waitFor(() => expect(sessions).toHaveBeenCalled());
  expect(screen.getByRole("button", { name: "Novo trabalho" })).toHaveProperty("disabled", false);
});

test("o seletor nativo cadastra a pasta quando a busca não encontra subprojetos", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  const add = vi.spyOn(api, "addProject").mockResolvedValue(project);
  const discover = vi.spyOn(api, "discoverProjects").mockResolvedValue({ path: project.path, projects: [], truncated: false });
  const invoke = vi.fn(async (command: string) =>
    command === "plugin:dialog|open" ? project.path : { sessions: [], unreadable: 0 },
  );
  vi.stubGlobal("__TAURI__", { core: { invoke } });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Adicionar projeto" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Adicionar projeto" }));
  fireEvent.click(dialog.getByRole("button", { name: /Escolher pasta/ }));
  await waitFor(() => expect(add).toHaveBeenCalledWith(project.path));
  expect(discover).toHaveBeenCalledWith(project.path);
  expect(invoke).toHaveBeenCalledWith("plugin:dialog|open", {
    options: { directory: true, multiple: false, title: "Escolher pasta do projeto" },
  });
});

test("sem o desktop, preserva o caminho escolhido e mantém o foco ao navegar e fechar", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  const add = vi.spyOn(api, "addProject").mockResolvedValue(project);
  const chosen = "/home/eu/Projetos/meu-app ";
  const browse = vi.spyOn(api, "browseDirectories").mockImplementation(async (path) => {
    if (path === "/home/eu/Projetos") {
      return { path, parent: "/home/eu", workspaces: [], dirs: [
        { name: "meu-app", path: "/home/eu/Projetos/meu-app" },
        { name: "repo com espaço final", path: chosen },
      ] };
    }
    if (path === chosen) return { path, parent: "/home/eu/Projetos", workspaces: [], dirs: [] };
    return { path: "/home/eu", parent: null, workspaces: [], dirs: [{ name: "Projetos", path: "/home/eu/Projetos" }] };
  });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Adicionar projeto" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Adicionar projeto" }));
  // Sem o Tauri não há seletor nativo: o botão abre o navegador de pastas, que começa na pasta pessoal.
  const toggle = dialog.getByRole("button", { name: /Escolher pasta/ });
  fireEvent.click(toggle);
  const parent = await dialog.findByRole("button", { name: "Projetos" });
  parent.focus();
  fireEvent.click(parent);
  await dialog.findByRole("button", { name: "repo com espaço final" });
  expect(document.activeElement).toBe(dialog.getByTitle("/home/eu/Projetos"));
  const result = await agent.act({ steps: [{ ref: "repo com espaço final", action: "press" }] });
  expect(result.ok, result.error?.message).toBe(true);
  await dialog.findByText("Nenhuma subpasta aqui.");
  fireEvent.click(dialog.getByRole("button", { name: "Usar esta pasta" }));

  expect(browse).toHaveBeenCalledWith("/home/eu/Projetos");
  expect(dialog.getByRole("textbox", { name: "Diretório do projeto" })).toHaveProperty("value", chosen);
  expect(dialog.queryByRole("button", { name: "Usar esta pasta" })).toBeNull();
  expect(document.activeElement).toBe(toggle);
  fireEvent.click(dialog.getByRole("button", { name: "Salvar projeto" }));
  await waitFor(() => expect(add).toHaveBeenCalledWith(chosen));
});

test("volta à última pasta acessível quando uma subpasta não pode ser aberta", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "browseDirectories").mockImplementation(async (path) => {
    if (!path) return { path: "/home/eu", parent: "/home", workspaces: [], dirs: [{ name: "Projetos", path: "/home/eu/Projetos" }] };
    if (path === "/home/eu/Projetos") {
      return { path, parent: "/home/eu", workspaces: [], dirs: [{ name: "Restrita", path: `${path}/Restrita` }] };
    }
    throw new ApiError("Permissão negada", 400);
  });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Adicionar projeto" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Adicionar projeto" }));
  const toggle = dialog.getByRole("button", { name: /Escolher pasta/ });
  fireEvent.click(toggle);
  fireEvent.click(await dialog.findByRole("button", { name: "Projetos" }));
  fireEvent.click(await dialog.findByRole("button", { name: "Restrita" }));
  await dialog.findByText(/Permissão negada/);
  fireEvent.click(dialog.getByRole("button", { name: "Voltar à pasta anterior" }));
  await dialog.findByRole("button", { name: "Restrita" });
  fireEvent.click(dialog.getByRole("button", { name: "Fechar" }));
  expect(document.activeElement).toBe(toggle);
});

test("carrega tarefas mais antigas a partir da última da página", async () => {
  const all = Array.from({ length: TASK_PAGE + 3 }, (_, i) => makeTask(i));
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  const tasks = vi.spyOn(api, "tasks").mockImplementation(async (limit = 200, before, filter) => {
    // As conversas de cada projeto têm consulta própria (`chat=true`): aqui, nenhuma.
    if (filter?.chat) return [];
    const start = before ? all.findIndex((t) => t.id === before) + 1 : 0;
    return all.slice(start, start + limit);
  });
  renderApp();
  await screen.findByRole("listbox", { name: "Tarefas — app" });
  await screen.findByRole("button", { name: `Mostrar mais ${TASK_PAGE - SIDEBAR_PAGE}` });

  const more = await agent.act({ steps: [{ ref: "Carregar tarefas mais antigas", action: "press" }] });
  expect(more.ok, more.error?.message).toBe(true);
  await screen.findByRole("button", { name: `Mostrar mais ${all.length - SIDEBAR_PAGE}` });
  expect(tasks).toHaveBeenLastCalledWith(TASK_PAGE, all[TASK_PAGE - 1]!.id);
  expect(screen.queryByRole("button", { name: "Carregar tarefas mais antigas" })).toBeNull();
});

test("a lateral mostra o pedido como título, a função como detalhe e o estado para leitores de tela", async () => {
  const withRole = makeTask(1);
  const plain: Task = { ...makeTask(2), role: null };
  const failed = { ...makeTask(3), role: null, status: "failed", failure: "rate_limit" } as Task;
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "tasks").mockResolvedValue([withRole, plain, failed]);
  vi.spyOn(api, "task").mockResolvedValue(plain);
  renderApp();
  const list = await screen.findByRole("listbox", { name: "Tarefas — app" });
  const [first, second, third] = within(list).getAllByRole("option");

  // O pedido aparece uma vez só; a função, quando existe, vem depois, com o agent.
  expect(within(first!).getAllByText("tarefa 1")).toHaveLength(1);
  expect(within(first!).getByText("função 1")).toBeTruthy();
  expect(within(first!).getByText("Claude Code")).toBeTruthy();
  expect(first!.textContent!.indexOf("tarefa 1")).toBeLessThan(first!.textContent!.indexOf("função 1"));
  expect(within(second!).getAllByText("tarefa 2")).toHaveLength(1);
  expect(screen.queryByText("Sem função")).toBeNull();

  // O estado fica no ponto, com o nome só para leitores de tela e na dica; sem barra colorida.
  const status = within(first!).getByText("Concluída:");
  expect(status.className).toContain("sr-only");
  expect(first!.querySelector("[title='Concluída']")).toBeTruthy();
  expect(first!.querySelector(".absolute")).toBeNull();
  expect(within(third!).getByText("Falhou:").className).toContain("sr-only");
  expect(within(third!).getByText("Limite de uso atingido.").className).not.toContain("sr-only");

  // Na tela da tarefa o título também é o pedido, num único cabeçalho.
  fireEvent.click(second!);
  const heading = await screen.findByRole("heading", { level: 1, name: "tarefa 2" });
  expect(screen.getAllByRole("heading", { level: 1 })).toEqual([heading]);
  await waitFor(() => expect(second!.getAttribute("aria-selected")).toBe("true"));
  expect(screen.queryByText("Sem função")).toBeNull();
});

test("a lateral pagina e recolhe as tarefas de um projeto", async () => {
  const all = Array.from({ length: SIDEBAR_PAGE * 3 + 5 }, (_, i) => makeTask(i));
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => (filter?.chat ? [] : all));
  renderApp();
  const list = await screen.findByRole("listbox", { name: "Tarefas — app" });
  expect(within(list).getAllByRole("option")).toHaveLength(SIDEBAR_PAGE);

  fireEvent.click(screen.getByRole("button", { name: `Mostrar mais ${all.length - SIDEBAR_PAGE}` }));
  expect(within(list).getAllByRole("option")).toHaveLength(SIDEBAR_PAGE * 3);
  fireEvent.click(screen.getByRole("button", { name: "Mostrar mais 5" }));
  expect(within(list).getAllByRole("option")).toHaveLength(all.length);
  fireEvent.click(screen.getByRole("button", { name: "Mostrar menos" }));
  expect(within(list).getAllByRole("option")).toHaveLength(SIDEBAR_PAGE);

  fireEvent.click(screen.getByRole("button", { name: `Tarefas · ${all.length}` }));
  await waitFor(() => expect(screen.queryByRole("listbox", { name: "Tarefas — app" })).toBeNull());
});

test("excluir uma tarefa pede confirmação e só então apaga", async () => {
  const task = makeTask(1);
  const other = makeTask(2);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  const tasks = vi.spyOn(api, "tasks").mockResolvedValue([task, other]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  const remove = vi.spyOn(api, "deleteTask").mockImplementation(async () => {
    tasks.mockResolvedValue([other]);
  });
  renderApp(`/tasks/${task.id}`);
  await screen.findByRole("heading", { name: task.prompt });

  {
    const opened = await agent.act({ steps: [{ ref: "Mais", action: "press" }] });
    expect(opened.ok, opened.error?.message).toBe(true);
  }
  fireEvent.click(await screen.findByRole("menuitem", { name: "Excluir" }));
  const dialog = within(await screen.findByRole("alertdialog", { name: "Excluir esta tarefa?" }));
  fireEvent.click(dialog.getByRole("button", { name: "Cancelar" }));
  expect(remove).not.toHaveBeenCalled();

  await chooseMore("Excluir");
  const again = within(await screen.findByRole("alertdialog", { name: "Excluir esta tarefa?" }));
  fireEvent.click(again.getByRole("button", { name: "Excluir tarefa" }));
  await waitFor(() => expect(remove).toHaveBeenCalledWith(task.id));
  const list = await screen.findByRole("listbox", { name: "Tarefas — app" });
  await waitFor(() => expect(within(list).queryByText(task.prompt)).toBeNull());
  expect(within(list).getByText(other.prompt)).toBeTruthy();
});

test("o menu de opções do projeto remove após confirmação", async () => {
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  const remove = vi.spyOn(api, "removeProject").mockResolvedValue(undefined);
  renderApp();
  await screen.findByRole("button", { name: "Opções de app" });
  fireEvent.contextMenu(screen.getByRole("button", { name: "Projeto app" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Remover projeto" }));
  const dialog = await screen.findByRole("alertdialog", { name: "Remover app?" });
  expect(remove).not.toHaveBeenCalled();
  fireEvent.click(within(dialog).getByRole("button", { name: "Remover projeto" }));
  await waitFor(() => expect(remove).toHaveBeenCalledWith(project.id, false));
});

test("o projeto clonado pode ser removido com a pasta, só se o usuário marcar", async () => {
  const cloned = { ...project, origin: { url: "https://github.com/acme/app", recent: false, fetched_at: project.created_at } };
  vi.spyOn(api, "projects").mockResolvedValue([cloned]);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  const remove = vi.spyOn(api, "removeProject").mockResolvedValue(undefined);
  renderApp();
  await screen.findByRole("button", { name: "Opções de app" });
  fireEvent.contextMenu(screen.getByRole("button", { name: "Projeto app" }));
  expect(await screen.findByRole("menuitem", { name: "Buscar do remoto" })).toBeTruthy();
  fireEvent.click(screen.getByRole("menuitem", { name: "Remover projeto" }));
  const dialog = await screen.findByRole("alertdialog", { name: "Remover app?" });
  const box = within(dialog).getByRole("checkbox", { name: /Apagar também a pasta/ });
  expect(box.getAttribute("aria-checked")).toBe("false");
  expect(dialog.textContent).toContain("arquivos do diretório não são apagados");
  fireEvent.click(box);
  expect(dialog.textContent).toContain("apaga essa pasta com tudo");
  expect(dialog.textContent).not.toContain("não são apagados");
  fireEvent.click(within(dialog).getByRole("button", { name: "Remover projeto" }));
  await waitFor(() => expect(remove).toHaveBeenCalledWith(project.id, true));
});

test("o projeto mostra só a quantidade de tarefas ativas, como número ou indicador", async () => {
  const running = { ...makeTask(1), status: "running" as const };
  const queued = { ...makeTask(2), status: "queued" as const };
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "tasks").mockResolvedValue([running, queued, makeTask(3), makeTask(4)]);
  renderApp();
  const header = await screen.findByRole("button", { name: "Projeto app" });
  await waitFor(() => expect(header.querySelector("[data-activity=count]")?.textContent).toContain("2 em andamento"));
  expect(within(header).queryByText("4")).toBeNull();
  cleanup();

  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", activityIndicator: "dot" }));
  renderApp();
  const again = await screen.findByRole("button", { name: "Projeto app" });
  await waitFor(() => expect(again.querySelector("[data-activity=dot]")).not.toBeNull());
  expect(again.querySelector("[data-activity=dot]")?.textContent).toBe("2 em andamento");
});

test("o cabeçalho do projeto mostra a branch, as mudanças locais e a distância do remoto", async () => {
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  const git = vi.spyOn(api, "projectGit").mockResolvedValue({
    root: project.path,
    branch: "feat/git",
    head: { id: "abc1234def", short_id: "abc1234", summary: "feat: git na lateral", author: "Dev", time: "2026-11-24T00:00:00Z" },
    upstream: "origin/feat/git",
    ahead: 2,
    behind: 1,
    staged: 1,
    unstaged: 2,
    untracked: 0,
    conflicted: 0,
  });
  renderApp();
  const header = await screen.findByRole("button", { name: "Projeto app" });
  await waitFor(() => expect(header.querySelector("[data-git]")).not.toBeNull());
  expect(git).toHaveBeenCalledWith(project.id);
  const summary = header.querySelector("[data-git]")!;
  expect(summary.textContent).toContain("feat/git");
  expect(summary.textContent).toContain("±3");
  expect(summary.textContent).toContain("↑2");
  expect(summary.textContent).toContain("↓1");
  expect(summary.getAttribute("title")).toContain("1 preparada · 2 modificadas");
  expect(summary.getAttribute("title")).toContain("origin/feat/git: 2 à frente, 1 atrás");
});

test("a lateral lembra projetos, seções e a última tarefa ao reabrir o app", async () => {
  const other: Project = { id: "p2", name: "outro", path: "/home/dev/outro", created_at: project.created_at };
  const task = makeTask(1);
  vi.spyOn(api, "projects").mockResolvedValue([project, other]);
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Projeto outro" }));
  fireEvent.click(within(await screen.findByRole("listbox", { name: "Tarefas — app" })).getAllByRole("option")[0]!);
  await waitFor(() => expect(JSON.parse(localStorage.getItem("av.sidebar")!).last).toBe(`/tasks/${task.id}`));
  fireEvent.click(screen.getByRole("button", { name: "Projeto outro" }));
  cleanup();
  resetSidebarState();

  renderApp();
  const list = await screen.findByRole("listbox", { name: "Tarefas — app" });
  await waitFor(() => expect(within(list).getAllByRole("option")[0]!.getAttribute("aria-selected")).toBe("true"));
  expect(screen.getByRole("button", { name: "Projeto outro" }).getAttribute("aria-expanded")).toBe("false");

  fireEvent.click(screen.getByRole("button", { name: "Tarefas · 1" }));
  await waitFor(() => expect(screen.queryByRole("listbox", { name: "Tarefas — app" })).toBeNull());
  expect(JSON.parse(localStorage.getItem("av.sidebar")!).collapsed).toEqual({ "p1:tasks": true });
});

test("a sessão local abre no centro o que mudou no projeto desde o HEAD, em modo de leitura", async () => {
  vi.spyOn(api, "projectGit").mockResolvedValue({
    root: project.path, branch: "main", head: null, upstream: null, ahead: 0, behind: 0, staged: 0, unstaged: 1, untracked: 0, conflicted: 0,
  });
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([
    { ...project, id: "p0", name: "raiz", path: "/home/dev" },
    project,
  ]);
  const session = {
    task_id: null,
    id: "s1", agent: "claude_code" as const, title: "sessão local", cwd: project.path, updated_at_ms: 0, archived: false,
  };
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [session], unreadable: 0 });
  vi.spyOn(api, "sessionConversation").mockResolvedValue([]);
  const changes = vi.spyOn(api, "projectChanges").mockResolvedValue({
    files: [{
      path: "src/main.ts", old_path: null, change: "modified", additions: 1, deletions: 1,
      binary: false, truncated: false, patch: "@@ -1 +1 @@\n-antes\n+depois\n",
    }],
    omitted: 0, additions: 1, deletions: 1, target_branch: "main",
  });
  vi.spyOn(api, "projectFile").mockResolvedValue({ text: "depois\n", revision: "r1" });
  const base = vi.spyOn(api, "projectFileBase").mockResolvedValue("antes\n");
  renderApp("/sessions/claude_code/s1");

  // Os detalhes da sessão listam o que mudou na pasta, e o diff abre no editor do centro.
  fireEvent.click(await screen.findByRole("button", { name: /^Alterações/ }));
  fireEvent.click(await screen.findByRole("button", { name: "1 mudança fora de commit na pasta" }));
  fireEvent.click(await screen.findByRole("button", { name: "Ver diferenças de src/main.ts" }));
  expect(changes).toHaveBeenCalledWith("p1");
  await screen.findByRole("region", { name: "Arquivos abertos" });
  const panel = screen.getByRole("region", { name: "Arquivos abertos" });
  expect(await within(panel).findByText("antes", { exact: false })).toBeTruthy();
  expect(base).toHaveBeenCalledWith("p1", "src/main.ts");

  fireEvent.click(within(panel).getByRole("button", { name: "Ver arquivo" }));
  const editor = await within(panel).findByRole<HTMLTextAreaElement>("textbox", { name: "Ver src/main.ts" });
  expect(editor.readOnly).toBe(true);
  expect(within(panel).queryByText("Salvar arquivo")).toBeNull();
});

test("o menu age na tarefa clicada sem trocar a conversa aberta", async () => {
  const active = makeTask(1);
  const other = makeTask(2);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "tasks").mockResolvedValue([active, other]);
  vi.spyOn(api, "task").mockResolvedValue(active);
  const pin = vi.spyOn(api, "annotateTask").mockResolvedValue({ ...other, pinned: true });
  renderApp(`/tasks/${active.id}`);
  await screen.findByRole("heading", { name: active.prompt });
  const list = within(await screen.findByRole("listbox", { name: "Tarefas — app" }));
  fireEvent.contextMenu(await list.findByText(other.prompt));
  const menu = within(await screen.findByRole("menu"));
  expect(menu.queryByRole("menuitem", { name: "Cancelar" })).toBeNull();
  fireEvent.click(menu.getByRole("menuitem", { name: "Fixar no topo da lateral" }));
  await waitFor(() => expect(pin).toHaveBeenCalledWith(other.id, { pinned: true }));
  expect(screen.getByRole("heading", { name: active.prompt })).toBeTruthy();
});

test("cancelar pelo menu da lateral pede confirmação para a tarefa e as subtarefas", async () => {
  const task = { ...makeTask(1), status: "running" as const };
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  const cancel = vi.spyOn(api, "cancel").mockResolvedValue();
  renderApp();
  const list = within(await screen.findByRole("listbox", { name: "Tarefas — app" }));
  fireEvent.contextMenu(await list.findByText(task.prompt));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Cancelar" }));
  const dialog = await screen.findByRole("alertdialog");
  expect(cancel).not.toHaveBeenCalled();
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar tudo" }));
  await waitFor(() => expect(cancel).toHaveBeenCalledWith(task.id));
});

test("Shift+F10 abre as opções do projeto e Escape fecha sem remover", async () => {
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  const remove = vi.spyOn(api, "removeProject").mockResolvedValue(undefined);
  renderApp();
  const header = await screen.findByRole("button", { name: "Projeto app" });
  header.focus();
  fireEvent.keyDown(header, { key: "F10", code: "F10", shiftKey: true });
  const item = await screen.findByRole("menuitem", { name: "Remover projeto" });
  fireEvent.keyDown(item, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("menuitem", { name: "Remover projeto" })).toBeNull());
  expect(remove).not.toHaveBeenCalled();
});

test("renomear pela lateral usa a tarefa clicada e só grava ao salvar", async () => {
  const task = makeTask(1);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  const save = vi.spyOn(api, "annotateTask").mockResolvedValue({ ...task, title: "Entrega" });
  renderApp();
  const list = within(await screen.findByRole("listbox", { name: "Tarefas — app" }));
  fireEvent.contextMenu(await list.findByText(task.prompt));
  expect(await screen.findByRole("menuitem", { name: "Copiar prompt" })).toBeTruthy();
  expect(screen.getByRole("menuitem", { name: "Copiar link" })).toBeTruthy();
  fireEvent.click(screen.getByRole("menuitem", { name: "Renomear" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Renomear" }));
  expect(save).not.toHaveBeenCalled();
  expect(dialog.getByRole("textbox", { name: "Nome" })).toBeTruthy();
  const result = await agent.act({ steps: [
    { ref: "Nome", action: "setValue", args: ["Entrega"] },
    { ref: "Salvar", action: "press" },
  ] });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(save).toHaveBeenCalledWith(task.id, { title: "Entrega" }));
});

test("com a tarefa aberta no meio da lista, não sobra um Mostrar menos que não recolhe nada", async () => {
  const all = Array.from({ length: SIDEBAR_PAGE * 2 }, (_, i) => makeTask(i));
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => (filter?.chat ? [] : all));
  vi.spyOn(api, "task").mockImplementation(async (id) => all.find((task) => task.id === id)!);
  renderApp();
  const list = await screen.findByRole("listbox", { name: "Tarefas — app" });
  fireEvent.click(screen.getByRole("button", { name: `Mostrar mais ${SIDEBAR_PAGE}` }));
  fireEvent.click(within(list).getAllByRole("option")[14]!);
  await waitFor(() => expect(within(list).getAllByRole("option")[14]!.getAttribute("aria-selected")).toBe("true"));
  fireEvent.click(screen.getByRole("button", { name: "Mostrar menos" }));
  expect(within(list).getAllByRole("option")).toHaveLength(15);
  expect(screen.queryByRole("button", { name: "Mostrar menos" })).toBeNull();
});
