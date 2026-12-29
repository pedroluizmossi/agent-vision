import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Preset, type ProjectCode, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const project = { id: "p1", name: "pedidos", path: "/projetos/pedidos", created_at: "2026-11-24T00:00:00Z" };
const estoque = { id: "p2", name: "estoque", path: "/projetos/estoque", created_at: "2026-11-24T00:00:00Z" };

const overview: Extract<ProjectCode, { status: "indexed" }> = {
  status: "indexed",
  provider: "Code Index",
  server: "https://indice.exemplo.com",
  repo: {
    name: "acme__pedidos", display_name: "pedidos", status: "indexed", language: "Java", layer: "backend",
    owners: ["vendas/pedidos"], summary: "Serviço de pedidos da loja.", tags: [], card_stale: true,
    commit: "abc1234def", indexed_at: new Date(Date.now() - 3_600_000).toISOString(), default_branch: "main", files: 215,
  },
  local: { head: "fff0000", ahead: 3, behind: 0 },
  entrypoints: [],
  central_files: [{ path: "src/main/Pedido.java", callers: 11, files: 8, symbol: "Pedido.criar", line: 14 }],
  docs: [
    { title: "Arquitetura de pedidos", url: "https://wiki.exemplo.com/pedidos" },
    { title: "Página sem link seguro", url: "javascript:alert(1)" },
  ],
  docs_total: 2,
  api_pages: 30,
  uses: 12,
  used_by: [
    {
      name: "acme__estoque", display_name: "estoque", project_id: "p2", project_name: "estoque",
      libs: [{ lib: "br.acme:pedidos-client", version: "1.6.1", latest: "1.6.2", behind: true, path: "pom.xml", line: 12 }],
    },
    { name: "acme__loja-frontend", display_name: "loja-frontend", project_id: null, project_name: null, libs: [] },
  ],
  used_by_total: 2,
  outdated: [
    { repo: "auditoria", lib: "br.acme:auditoria", version: "1.3.0", latest: "1.3.11", behind: true, path: "pom.xml", line: 8 },
  ],
  vulnerabilities: {
    critical: 0, high: 4, medium: 3, low: 0, stale: false, fetched_at: null,
    project_url: "https://dt.exemplo.com/projects/1",
    libs: [{ lib: "commons-io:commons-io", version: "2.5", worst: "HIGH", ids: ["CVE-2024-47554", "CVE-2021-29425"] }],
  },
  partial: ["docs"],
  fetched_at: new Date().toISOString(),
};

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project, estoque]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectCommits").mockResolvedValue(null);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "repoStatus").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderAt(path: string) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

async function section() {
  const heading = await screen.findByRole("heading", { name: "Code Index", level: 2 });
  return within(heading.closest("section")!);
}

async function delegatePrompt() {
  const dialog = await screen.findByRole("dialog", { name: "Delegar tarefa" });
  return within(dialog).getByRole<HTMLTextAreaElement>("textbox", { name: "Instruções" });
}

test("a visão do projeto mostra o que o code-index sabe do repositório", async () => {
  vi.spyOn(api, "projectCode").mockResolvedValue(overview);
  renderAt("/projects/p1");
  const ci = await section();
  expect(ci.getByText("Serviço de pedidos da loja.")).toBeTruthy();
  expect(ci.getByText("vendas/pedidos")).toBeTruthy();
  expect(ci.getByText("backend")).toBeTruthy();
  expect(ci.getByText(/indexado .* · abc1234/)).toBeTruthy();
  expect(ci.getByText("215 arquivos")).toBeTruthy();
  expect(ci.getByText(/seu HEAD está 3 commits à frente do índice/)).toBeTruthy();
  expect(ci.getByText("resumo desatualizado")).toBeTruthy();
  expect(ci.getByText("11 chamadores")).toBeTruthy();
  expect(ci.getByRole("link", { name: "Arquitetura de pedidos" })).toBeTruthy();
  // Link que não é https vira só texto.
  expect(ci.getByText("Página sem link seguro").closest("a")).toBeNull();
  expect(ci.getByText("+ 30 páginas de API")).toBeTruthy();
  expect(ci.getByText("loja-frontend")).toBeTruthy();
  expect(ci.getByText("Usa 12 repositórios internos")).toBeTruthy();
  const severities = within(ci.getByRole("list", { name: "Vulnerabilidades por gravidade" }));
  expect(severities.getByText("4 altas")).toBeTruthy();
  expect(severities.getByText("3 médias")).toBeTruthy();
  expect(ci.getByTitle("commons-io:commons-io").textContent).toBe("commons-io:commons-io@2.5");
  expect(ci.getByText("CVE-2024-47554, CVE-2021-29425")).toBeTruthy();
  expect(ci.queryByRole("button", { name: /Mostrar todas/ })).toBeNull();
  expect(ci.getByText("Parte das informações não veio do servidor: documentação.")).toBeTruthy();
});

test("com muitas bibliotecas vulneráveis, as demais ficam atrás de Mostrar todas", async () => {
  const libs = Array.from({ length: 6 }, (_, i) => ({ lib: `lib-${i}`, version: "1.0", worst: "LOW", ids: [] }));
  vi.spyOn(api, "projectCode").mockResolvedValue({ ...overview, vulnerabilities: { ...overview.vulnerabilities!, libs } });
  renderAt("/projects/p1");
  const ci = await section();
  expect(ci.getByTitle("lib-3")).toBeTruthy();
  expect(ci.queryByTitle("lib-5")).toBeNull();
  fireEvent.click(ci.getByRole("button", { name: "Mostrar todas (6)" }));
  expect(await ci.findByTitle("lib-5")).toBeTruthy();
});

test("resumo longo começa recolhido e abre em Mostrar mais", async () => {
  const summary = "Serviço de pedidos. ".repeat(20).trim();
  vi.spyOn(api, "projectCode").mockResolvedValue({ ...overview, repo: { ...overview.repo, summary } });
  renderAt("/projects/p1");
  const ci = await section();
  const toggle = ci.getByRole("button", { name: "Mostrar mais" });
  expect(ci.getByText(summary).className).toContain("line-clamp-3");
  fireEvent.click(toggle);
  expect(ci.getByText(summary).className).not.toContain("line-clamp-3");
  expect(ci.getByRole("button", { name: "Mostrar menos" }).getAttribute("aria-expanded")).toBe("true");
});

test("um arquivo central abre o Delegar com a referência no projeto", async () => {
  vi.spyOn(api, "projectCode").mockResolvedValue(overview);
  renderAt("/projects/p1");
  const ci = await section();
  fireEvent.click(ci.getByRole("button", { name: "Perguntar a um agent sobre src/main/Pedido.java" }));
  const prompt = await delegatePrompt();
  await waitFor(() => expect(prompt.value).toBe("Em `src/main/Pedido.java:L14`:\n\n"));
  expect(within(await screen.findByRole("dialog", { name: "Delegar tarefa" })).getByText(project.path, { selector: "[data-slot=field-description]" })).toBeTruthy();
});

test("delegar correção monta o prompt com as bibliotecas vulneráveis", async () => {
  vi.spyOn(api, "projectCode").mockResolvedValue(overview);
  renderAt("/projects/p1");
  const ci = await section();
  fireEvent.click(ci.getByRole("button", { name: "Delegar correção" }));
  const prompt = await delegatePrompt();
  await waitFor(() => expect(prompt.value).toContain("Atualize as dependências vulneráveis de pedidos"));
  expect(prompt.value).toContain("- commons-io:commons-io@2.5 (HIGH): CVE-2024-47554, CVE-2021-29425");
  expect(prompt.value).toContain("rode o build e os testes");
});

test("fora do índice vira uma linha", async () => {
  const lookup = vi.spyOn(api, "projectCode").mockResolvedValue({ status: "not_indexed", provider: "Code Index", remote: "acme/pedidos" });
  renderAt("/projects/p1");
  expect(await screen.findByText("acme/pedidos não está no Code Index.")).toBeTruthy();
  expect(lookup).toHaveBeenCalledWith("p1");
});

test("sem configuração não mostra nada", async () => {
  vi.spyOn(api, "projectCode").mockResolvedValue({ status: "not_configured", provider: "Code Index", problem: "sem servidor" });
  renderAt("/projects/p1");
  await screen.findByRole("heading", { name: "pedidos", level: 1 });
  await waitFor(() => expect(api.projectCode).toHaveBeenCalled());
  expect(screen.queryByText("Consultando o índice de código…")).toBeNull();
  expect(screen.queryByRole("heading", { name: "Code Index" })).toBeNull();
  expect(screen.queryByText(/sem servidor/)).toBeNull();
});

test("erro do servidor mostra a mensagem e tentar de novo passa por cima do cache", async () => {
  const lookup = vi.spyOn(api, "projectCode")
    .mockRejectedValueOnce(new Error("o code-index recusou o token (HTTP 401)"))
    .mockResolvedValue(overview);
  renderAt("/projects/p1");
  expect(await screen.findByText("Não foi possível consultar o índice de código: o code-index recusou o token (HTTP 401)")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Tentar de novo" }));
  await waitFor(() => expect(lookup).toHaveBeenCalledWith("p1", true));
  expect(await screen.findByText("Serviço de pedidos da loja.")).toBeTruthy();
});

test("quem usa liga ao projeto local e delega a atualização em cada dependente", async () => {
  vi.spyOn(api, "projectCode").mockResolvedValue(overview);
  const submit = vi.spyOn(api, "submit").mockImplementation(async (spec) => ({ ...taskDefaults, id: "nova", status: "queued", ...spec } as Task));
  renderAt("/projects/p1");
  const ci = await section();
  expect(ci.getByRole("link", { name: "estoque" }).getAttribute("href")).toContain("/projects/p2");
  expect(ci.getByText("usa 1.6.1 · última 1.6.2")).toBeTruthy();
  fireEvent.click(ci.getByRole("button", { name: /Delegar no dependente local/ }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar nos dependentes" }));
  expect((dialog.getByRole("checkbox", { name: /estoque/ }) as HTMLElement).getAttribute("aria-checked")).toBe("true");
  fireEvent.click(dialog.getByRole("button", { name: "Criar 1 tarefa" }));
  await waitFor(() => expect(submit).toHaveBeenCalledTimes(1));
  const spec = submit.mock.calls[0][0];
  expect(spec).toMatchObject({ agent: "claude_code", cwd: "/projetos/estoque", autonomy: "full", isolated: true });
  expect(spec.prompt).toContain("pedidos publicou versões novas");
  expect(spec.prompt).toContain("- br.acme:pedidos-client: 1.6.1 → 1.6.2 (pom.xml:12)");
});

test("bibliotecas internas desatualizadas viram um pedido de atualização", async () => {
  vi.spyOn(api, "projectCode").mockResolvedValue(overview);
  renderAt("/projects/p1");
  const ci = await section();
  const block = within(ci.getByRole("heading", { name: "Bibliotecas internas desatualizadas" }).closest("section")!);
  expect(block.getByText("br.acme:auditoria")).toBeTruthy();
  fireEvent.click(block.getByRole("button", { name: "Delegar atualização" }));
  const prompt = await delegatePrompt();
  await waitFor(() => expect(prompt.value).toContain("Atualize as bibliotecas internas de pedidos"));
  expect(prompt.value).toContain("- br.acme:auditoria: 1.3.0 → 1.3.11 (pom.xml:8) [auditoria]");
});

const assistant: Preset = {
  id: "assistente", name: "Assistente de ajuda", description: "", agent: "claude_code", model: "sonnet", effort: null,
  autonomy: "read_only", isolated: false, instructions: "Use o índice.", delegates_to: [],
  created_at: "2026-11-24T00:00:00Z", updated_at: "2026-11-24T00:00:00Z",
};

test("o botão de ajuda pergunta ao assistente no projeto da tela e abre a conversa", async () => {
  vi.spyOn(api, "projectCode").mockResolvedValue({ status: "not_indexed", provider: "Code Index", remote: "acme/pedidos" });
  vi.spyOn(api, "helpReady").mockResolvedValue({ ready: true });
  const ensure = vi.spyOn(api, "helpAssistant").mockResolvedValue({ preset: assistant, cwd: "/dados/help" });
  const chat: Task = { ...taskDefaults, id: "chat-1", agent: "claude_code", prompt: "onde fica o login?", cwd: project.path, status: "running", chat: true, role: "Assistente de ajuda" } as Task;
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  vi.spyOn(api, "task").mockResolvedValue(chat);
  vi.spyOn(api, "events").mockResolvedValue([]);
  renderAt("/projects/p1");
  await screen.findByRole("heading", { name: "pedidos", level: 1 });
  fireEvent.click(screen.getByRole("button", { name: "Perguntar ao assistente" }));
  const panel = within(await screen.findByRole("region", { name: "Ajuda" }));
  expect(panel.getByRole("button", { name: "O que o pedidos faz e por onde começo a ler?" })).toBeTruthy();
  fireEvent.input(panel.getByRole("textbox", { name: "Pergunta" }), { target: { value: "onde fica o login?" } });
  fireEvent.click(panel.getByRole("button", { name: "Perguntar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({
    agent: "claude_code", autonomy: "read_only", preset_id: "assistente", chat: true, cwd: project.path, prompt: "onde fica o login?",
  })));
  expect(ensure).toHaveBeenCalled();
  // A conversa aberta fica guardada e o painel mostra o chat.
  await waitFor(() => expect(JSON.parse(localStorage.getItem("av.help.chat") ?? "null")).toBe("chat-1"));
  expect(await panel.findByRole("button", { name: "Nova conversa" })).toBeTruthy();
});

test("a primeira pergunta ao assistente leva imagem", async () => {
  vi.spyOn(api, "projectCode").mockResolvedValue({ status: "not_indexed", provider: "Code Index", remote: "acme/pedidos" });
  vi.spyOn(api, "helpReady").mockResolvedValue({ ready: true });
  vi.spyOn(api, "helpAssistant").mockResolvedValue({ preset: assistant, cwd: "/dados/help" });
  const upload = vi.spyOn(api, "uploadPendingAttachment").mockResolvedValue({ name: "abc.png", path: "/dados/pending/abc.png", mime: "image/png" });
  const chat: Task = { ...taskDefaults, id: "chat-1", agent: "claude_code", prompt: "que erro é esse?", cwd: project.path, status: "running", chat: true } as Task;
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  vi.spyOn(api, "task").mockResolvedValue(chat);
  vi.spyOn(api, "events").mockResolvedValue([]);
  renderAt("/projects/p1");
  await screen.findByRole("heading", { name: "pedidos", level: 1 });
  fireEvent.click(screen.getByRole("button", { name: "Perguntar ao assistente" }));
  const region = await screen.findByRole("region", { name: "Ajuda" });
  const image = new File(["x"], "erro.png", { type: "image/png" });
  fireEvent.change(region.querySelector<HTMLInputElement>('input[type="file"]')!, { target: { files: [image] } });
  await waitFor(() => expect(upload).toHaveBeenCalledWith(image));
  const panel = within(region);
  expect(await panel.findByRole("button", { name: "Tirar erro.png" })).toBeTruthy();
  fireEvent.input(panel.getByRole("textbox", { name: "Pergunta" }), { target: { value: "que erro é esse?" } });
  await waitFor(() => expect((panel.getByRole("button", { name: "Perguntar" }) as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(panel.getByRole("button", { name: "Perguntar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({
    preset_id: "assistente", prompt: "que erro é esse?", attachments: ["abc.png"],
  })));
});

test("sem índice de código o bot avisa; a preferência esconde o botão", async () => {
  vi.spyOn(api, "projectCode").mockResolvedValue({ status: "not_configured", provider: "Code Index", problem: "sem servidor" });
  vi.spyOn(api, "helpReady").mockResolvedValue({ ready: false });
  renderAt("/");
  fireEvent.click(await screen.findByRole("button", { name: "Perguntar ao assistente" }));
  const panel = within(await screen.findByRole("region", { name: "Ajuda" }));
  // Sem projeto e sem índice não há de onde responder: o envio fica bloqueado.
  expect(await panel.findByText(/Nenhum índice de código está configurado. Configure, ou escolha um projeto/)).toBeTruthy();
  fireEvent.input(panel.getByRole("textbox", { name: "Pergunta" }), { target: { value: "oi" } });
  expect(panel.getByRole("button", { name: "Perguntar" }).hasAttribute("disabled")).toBe(true);
  fireEvent.click(panel.getByRole("button", { name: "Fechar a ajuda" }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Ajuda" })).toBeNull());

  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", helpBot: false }));
  cleanup();
  renderAt("/");
  await screen.findByRole("button", { name: "Configurações" });
  expect(screen.queryByRole("button", { name: "Perguntar ao assistente" })).toBeNull();
});

test("fora de um projeto, a pergunta vai sem projeto, na pasta do assistente", async () => {
  vi.spyOn(api, "helpReady").mockResolvedValue({ ready: true });
  vi.spyOn(api, "helpAssistant").mockResolvedValue({ preset: assistant, cwd: "/dados/help" });
  const chat: Task = { ...taskDefaults, id: "chat-2", agent: "claude_code", prompt: "x", cwd: "/dados/help", status: "running", chat: true } as Task;
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  vi.spyOn(api, "task").mockResolvedValue(chat);
  vi.spyOn(api, "events").mockResolvedValue([]);
  renderAt("/");
  fireEvent.click(await screen.findByRole("button", { name: "Perguntar ao assistente" }));
  const panel = within(await screen.findByRole("region", { name: "Ajuda" }));
  expect(panel.getByRole("combobox", { name: "Projeto usado como contexto" }).textContent).toContain("Sem projeto (só o índice de código)");
  fireEvent.click(panel.getByRole("button", { name: "Que repositório cuida do envio de e-mail?" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({
    cwd: "/dados/help", prompt: "Que repositório cuida do envio de e-mail?", preset_id: "assistente",
  })));
});

test("o painel de ajuda redimensiona pela alça e guarda o tamanho", async () => {
  vi.spyOn(api, "helpReady").mockResolvedValue({ ready: true });
  renderAt("/");
  fireEvent.click(await screen.findByRole("button", { name: "Perguntar ao assistente" }));
  const region = await screen.findByRole("region", { name: "Ajuda" });
  const grip = within(region).getByRole("button", { name: "Redimensionar a ajuda" });
  expect(region.style.width).toBe("416px");
  // Preso no canto inferior direito: seta para a esquerda alarga, para cima aumenta a altura.
  fireEvent.keyDown(grip, { key: "ArrowLeft" });
  fireEvent.keyDown(grip, { key: "ArrowUp" });
  expect(region.style.width).toBe("448px");
  expect(region.style.height).toBe("640px");
  await waitFor(() => expect(JSON.parse(localStorage.getItem("av.layout.help") ?? "null")).toEqual({ w: 448, h: 640 }));
  // Nunca abaixo do mínimo; duplo clique volta ao padrão.
  for (let i = 0; i < 10; i++) fireEvent.keyDown(grip, { key: "ArrowRight" });
  expect(region.style.width).toBe("320px");
  fireEvent.doubleClick(grip);
  expect(region.style.width).toBe("416px");
});

test("dois cliques em Perguntar abrem uma conversa só", async () => {
  vi.spyOn(api, "projectCode").mockResolvedValue({ status: "not_indexed", provider: "Code Index", remote: "acme/pedidos" });
  let ready = () => {};
  vi.spyOn(api, "helpAssistant").mockImplementation(() => new Promise((resolve) => {
    ready = () => resolve({ preset: assistant, cwd: "/dados/help" });
  }));
  const chat: Task = { ...taskDefaults, id: "chat-1", agent: "claude_code", prompt: "oi", cwd: project.path, status: "running", chat: true } as Task;
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  vi.spyOn(api, "task").mockResolvedValue(chat);
  vi.spyOn(api, "events").mockResolvedValue([]);
  renderAt("/projects/p1");
  await screen.findByRole("heading", { name: "pedidos", level: 1 });
  fireEvent.click(screen.getByRole("button", { name: "Perguntar ao assistente" }));
  const panel = within(await screen.findByRole("region", { name: "Ajuda" }));
  const suggestion = panel.getByRole<HTMLButtonElement>("button", { name: "O que o pedidos faz e por onde começo a ler?" });
  fireEvent.click(suggestion);
  await waitFor(() => expect(api.helpAssistant).toHaveBeenCalledTimes(1));
  expect(suggestion.disabled).toBe(true);
  fireEvent.submit(panel.getByRole("form", { name: panel.getByRole("form").getAttribute("aria-label")! }));
  fireEvent.click(suggestion);
  ready();
  await waitFor(() => expect(submit).toHaveBeenCalled());
  await panel.findByRole("button", { name: "Nova conversa" });
  expect(submit).toHaveBeenCalledTimes(1);
});

test("delegar nos dependentes: tentar de novo manda só o que falhou", async () => {
  const more = { ...overview.used_by[0]!, name: "faturas", project_id: "p1", project_name: "faturas" };
  vi.spyOn(api, "projectCode").mockResolvedValue({ ...overview, used_by: [...overview.used_by, more] });
  let full = true;
  const submit = vi.spyOn(api, "submit").mockImplementation(async (spec) => {
    if (full && spec.cwd === "/projetos/estoque") throw new Error("disco cheio");
    return { ...taskDefaults, id: "nova", status: "queued", ...spec } as Task;
  });
  renderAt("/projects/p1");
  fireEvent.click((await section()).getByRole("button", { name: /Delegar nos/ }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar nos dependentes" }));
  fireEvent.click(dialog.getByRole("button", { name: "Criar 2 tarefas" }));
  const retry = await dialog.findByRole("button", { name: "Criar 1 tarefa" });
  expect(submit).toHaveBeenCalledTimes(2);
  expect(dialog.getByRole("checkbox", { name: /faturas/ }).getAttribute("aria-checked")).toBe("false");
  full = false;
  fireEvent.click(retry);
  await waitFor(() => expect(submit).toHaveBeenCalledTimes(3));
  expect(submit.mock.calls[2]![0].cwd).toBe("/projetos/estoque");
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Delegar nos dependentes" })).toBeNull());
});
