import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, onTestFinished, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { runAction } from "@/lib/actions";
import { workbenchTabs } from "@/lib/workbench-tabs";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };

const baseTask: Task = {
  ...taskDefaults,
  id: "task-a",
  agent: "claude_code",
  title: "Corrigir login",
  prompt: "Corrigir login",
  cwd: project.path,
  autonomy: "full",
  status: "running",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: null,
  exit_code: null,
  session_id: "s1",
  cost_usd: 0.01,
  summary: null,
  retry_of: null,
  turns: 1,
};

const taskA: Task = baseTask;
const taskB: Task = {
  ...baseTask,
  id: "task-b",
  title: "Refatorar API",
  prompt: "Refatorar API",
  status: "completed",
  finished_at: "2026-11-24T00:05:00Z",
  exit_code: 0,
};

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.spyOn(api, "tasks").mockResolvedValue([taskA, taskB]);
  vi.spyOn(api, "task").mockImplementation(async (id) => (id === taskA.id ? taskA : taskB));
  vi.spyOn(api, "taskTree").mockImplementation(async (id) => [id === taskA.id ? taskA : taskB]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "bots").mockResolvedValue([]);
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp(initialEntries: string[] = ["/"]) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries }));
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return { client, router };
}

test("abre abas ao navegar, alterna entre elas, fecha e reabre", async () => {
  const { router } = renderApp(["/"]);

  const bar = await screen.findByRole("tablist", { name: "Abas abertas" });
  // Telas principais (como Início) ficam só nos ícones fixos do cabeçalho, não viram abas.
  expect(within(bar).queryByRole("tab", { name: "Início" })).toBeNull();

  await router.navigate({ to: "/tasks/$taskId", params: { taskId: taskA.id } });
  await waitFor(() =>
    expect(within(bar).getByRole("tab", { name: "Corrigir login" }).getAttribute("aria-selected")).toBe("true"),
  );
  expect(within(bar).getByTitle("Corrigir login · Rodando")).toBeTruthy();

  await router.navigate({ to: "/tasks/$taskId", params: { taskId: taskB.id } });
  await waitFor(() =>
    expect(within(bar).getByRole("tab", { name: "Refatorar API" }).getAttribute("aria-selected")).toBe("true"),
  );

  // Alterna clicando na aba anterior
  fireEvent.click(within(bar).getByRole("tab", { name: "Corrigir login" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/tasks/task-a"));

  // Fecha a aba ativa pelo botão ×
  fireEvent.click(within(bar).getByRole("button", { name: "Fechar Corrigir login" }));
  await waitFor(() => {
    expect(within(bar).queryByRole("tab", { name: "Corrigir login" })).toBeNull();
    expect(router.state.location.pathname).toBe("/tasks/task-b");
  });

  // Reabre pela ação de teclado/paleta
  runAction("tabs.reopen");
  await waitFor(() => {
    expect(within(bar).getByRole("tab", { name: "Corrigir login" }).getAttribute("aria-selected")).toBe("true");
    expect(router.state.location.pathname).toBe("/tasks/task-a");
  });
});

test("fixar aba mantém no início e protege contra fechamento", async () => {
  const { router } = renderApp(["/"]);
  const bar = await screen.findByRole("tablist", { name: "Abas abertas" });

  await router.navigate({ to: "/tasks/$taskId", params: { taskId: taskA.id } });
  await waitFor(() => expect(within(bar).getByRole("tab", { name: "Corrigir login" })).toBeTruthy());

  runAction("tabs.togglePin");
  await waitFor(() => {
    const tabs = within(bar).getAllByRole("tab");
    expect(tabs[0]?.textContent).toContain("Corrigir login");
    expect(within(bar).getByRole("button", { name: "Desafixar Corrigir login" })).toBeTruthy();
  });

  // Fechar aba ativa fixada não fecha
  runAction("tabs.close");
  expect(within(bar).getByRole("tab", { name: "Corrigir login" })).toBeTruthy();
});

test("resolve o título de chats fora da primeira página via api.task", async () => {
  const olderChat: Task = {
    ...baseTask,
    id: "d5fc0dfe-1111-2222-3333-444444444444",
    chat: true,
    title: "Planejar arquitetura",
    prompt: "Planejar arquitetura",
    status: "completed",
  };
  vi.spyOn(api, "tasks").mockResolvedValue([taskA]);
  vi.spyOn(api, "task").mockImplementation(async (id) => (id === olderChat.id ? olderChat : taskA));

  const { router } = renderApp(["/"]);
  const bar = await screen.findByRole("tablist", { name: "Abas abertas" });

  await router.navigate({ to: "/chat/$taskId", params: { taskId: olderChat.id } });
  await waitFor(() =>
    expect(within(bar).getByRole("tab", { name: "Planejar arquitetura" }).getAttribute("aria-selected")).toBe("true"),
  );
});

test("respeita a preferência workbenchTabs desligada", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", workbenchTabs: false }));
  renderApp(["/"]);

  await screen.findByRole("navigation", { name: "Navegação principal" });
  expect(screen.queryByRole("tablist", { name: "Abas abertas" })).toBeNull();
});

test("arrastar uma aba inativa muda a ordem, com as abas deslizando, sem navegar", async () => {
  // O jsdom não tem a Web Animations nem layout: cada aba mede a posição pela ordem no DOM.
  const animate = vi.fn((_frames: Keyframe[]) => ({ cancel() {} }));
  Object.defineProperty(HTMLElement.prototype, "animate", { configurable: true, value: animate });
  onTestFinished(() => { delete (HTMLElement.prototype as Partial<HTMLElement>).animate; });
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    // Sem largura, a visão principal não recebe a aba: aqui só a ordem interessa.
    if (!this.closest("[role=tablist]")) return new DOMRect();
    const tabs = [...(this.closest("[role=tablist]")?.querySelectorAll("[data-flip-id]") ?? [])];
    const index = this.dataset.flipId ? tabs.indexOf(this) : 0;
    return new DOMRect(index * 100, 0, 100, 32);
  });
  const { router } = renderApp(["/tasks/task-a"]);
  const bar = await screen.findByRole("tablist", { name: "Abas abertas" });
  const first = await within(bar).findByRole("tab", { name: "Corrigir login" });
  await router.navigate({ to: "/tasks/$taskId", params: { taskId: taskB.id } });
  const second = await within(bar).findByRole("tab", { name: "Refatorar API" });
  first.setPointerCapture = vi.fn();
  const wrap = (tab: HTMLElement) => tab.closest<HTMLElement>("[data-tab-key]")!;
  const pointer = { pointerId: 1, pointerType: "mouse", button: 0 };
  fireEvent.pointerDown(first, { ...pointer, clientX: 10 });
  fireEvent.pointerMove(first, { ...pointer, clientX: 50 });
  expect([wrap(first).style.transform, wrap(second).style.transform]).toEqual(["translateX(40px)", ""]);
  // Esc devolve tudo ao lugar, e soltar depois não muda nada.
  fireEvent.keyDown(first, { key: "Escape" });
  expect([wrap(first).style.transform, "dragging" in wrap(first).dataset]).toEqual(["", false]);
  fireEvent.pointerUp(first, { ...pointer, clientX: 160 });
  expect(within(bar).getAllByRole("tab")[0]).toBe(first);
  animate.mockClear();

  // Longe da barra na vertical e além do fim dela: a aba para no último lugar, e a vizinha abre espaço.
  fireEvent.pointerDown(first, { ...pointer, clientX: 10 });
  fireEvent.pointerMove(first, { ...pointer, clientX: 400, clientY: 300 });
  expect([wrap(first).style.transform, wrap(second).style.transform]).toEqual(["translateX(100px)", "translateX(-100px)"]);
  fireEvent.pointerUp(first, { ...pointer, clientX: 400, clientY: 300 });
  fireEvent.click(first, { detail: 1 });
  expect(within(bar).getAllByRole("tab")[0]).toBe(second);
  await waitFor(() => expect(animate.mock.calls.map(([frames]) => frames[0]!.transform)).toEqual([
    "translate(100px, 0px)",
    "translate(-100px, 0px)",
  ]));
  expect(router.state.location.pathname).toBe("/tasks/task-b");
  expect(JSON.parse(localStorage.getItem("av.workbenchTabs")!).tabs[0].key).toBe("/tasks/task-b");
});

test("a marca do grupo vai do nome à última aba dele à vista", async () => {
  const tab = (id: string, group?: string) => ({ key: `/tasks/${id}`, href: `/tasks/${id}`, group });
  localStorage.setItem("av.workbenchTabs", JSON.stringify({
    tabs: [tab("task-a", "g"), tab("task-b", "g"), tab("task-c")], groups: [{ id: "g", title: "Loja", color: "blue" }],
    activeKey: "/tasks/task-a", splitKey: null,
  }));
  workbenchTabs.reset();
  renderApp(["/tasks/task-a"]);
  const chip = await screen.findByRole("button", { name: /^Grupo Loja/ });
  const keys = (selector: string) => [...document.querySelectorAll<HTMLElement>(`[data-tab-key]${selector}`)].map((el) => el.dataset.tabKey);
  expect([keys("[data-grouped]"), keys("[data-group-end]")]).toEqual([["/tasks/task-a", "/tasks/task-b"], ["/tasks/task-b"]]);
  // Recolhido, só a ativa fica à vista: a marca termina nela.
  fireEvent.click(chip);
  await waitFor(() => expect(keys("[data-group-end]")).toEqual(["/tasks/task-a"]));
});

test("arrastar o nome do grupo leva o grupo inteiro, e soltar não o recolhe", async () => {
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    const items = [...(this.closest("[role=tablist]")?.querySelectorAll("[data-flip-id]") ?? [])];
    return items.includes(this) ? new DOMRect(items.indexOf(this) * 100, 0, 100, 32) : new DOMRect();
  });
  const [a, b] = ["/tasks/task-a", "/tasks/task-b"].map((key) => ({ key, href: key }));
  localStorage.setItem("av.workbenchTabs", JSON.stringify({
    tabs: [{ ...a, group: "g" }, b], groups: [{ id: "g", title: "Loja", color: "blue" }], activeKey: "/tasks/task-b", splitKey: null,
  }));
  workbenchTabs.reset();
  renderApp(["/tasks/task-b"]);
  const chip = await screen.findByRole("button", { name: /^Grupo Loja/ });
  const piece = (key: string) => document.querySelector<HTMLElement>(key)!.style.transform;
  chip.setPointerCapture = vi.fn();
  const pointer = { pointerId: 1, pointerType: "mouse", button: 0 };
  fireEvent.pointerDown(chip, { ...pointer, clientX: 10 });
  fireEvent.pointerMove(chip, { ...pointer, clientX: 90 });
  expect(["[data-tab-group]", '[data-tab-key="/tasks/task-a"]', '[data-tab-key="/tasks/task-b"]'].map(piece)).toEqual(["translateX(80px)", "translateX(80px)", "translateX(-200px)"]);
  fireEvent.pointerUp(chip, { ...pointer, clientX: 90 });
  fireEvent.click(chip, { detail: 1 });
  const { tabs, groups } = workbenchTabs.get();
  expect([tabs.map((tab) => tab.key), groups[0]!.collapsed]).toEqual([["/tasks/task-b", "/tasks/task-a"], undefined]);
});

test("arrastar um grupo depois de um recolhido criado mais tarde leva as abas dele junto", async () => {
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    const items = [...(this.closest("[role=tablist]")?.querySelectorAll("[data-flip-id]") ?? [])];
    return items.includes(this) ? new DOMRect(items.indexOf(this) * 100, 0, 100, 32) : new DOMRect();
  });
  const tab = (id: string, group?: string) => ({ key: `/tasks/${id}`, href: `/tasks/${id}`, group });
  // Na barra, "Docs" vem antes; na lista gravada, que segue a criação, vem depois.
  localStorage.setItem("av.workbenchTabs", JSON.stringify({
    tabs: [tab("task-c", "docs"), tab("task-a", "loja"), tab("task-b")],
    groups: [{ id: "loja", title: "Loja", color: "blue" }, { id: "docs", title: "Docs", color: "pink", collapsed: true }],
    activeKey: "/tasks/task-b", splitKey: null,
  }));
  workbenchTabs.reset();
  renderApp(["/tasks/task-b"]);
  const chip = await screen.findByRole("button", { name: /^Grupo Loja/ });
  const piece = (key: string) => document.querySelector<HTMLElement>(key)!.style.transform;
  chip.setPointerCapture = vi.fn();
  const pointer = { pointerId: 1, pointerType: "mouse", button: 0 };
  fireEvent.pointerDown(chip, { ...pointer, clientX: 110 });
  fireEvent.pointerMove(chip, { ...pointer, clientX: 190 });
  expect(['[data-tab-group="docs"]', '[data-tab-group="loja"]', '[data-tab-key="/tasks/task-a"]', '[data-tab-key="/tasks/task-b"]'].map(piece))
    .toEqual(["", "translateX(80px)", "translateX(80px)", "translateX(-200px)"]);
  fireEvent.pointerUp(chip, { ...pointer, clientX: 190 });
  expect(workbenchTabs.get().tabs.map(({ key }) => key)).toEqual(["/tasks/task-c", "/tasks/task-b", "/tasks/task-a"]);
});

/** Duas conversas abertas, com a segunda na visão principal. */
async function twoTabs() {
  const { router } = renderApp(["/tasks/task-a"]);
  const bar = await screen.findByRole("tablist", { name: "Abas abertas" });
  const first = await within(bar).findByRole("tab", { name: "Corrigir login" });
  await router.navigate({ to: "/tasks/$taskId", params: { taskId: taskB.id } });
  const second = await within(bar).findByRole("tab", { name: "Refatorar API" });
  await waitFor(() => expect(second.getAttribute("aria-selected")).toBe("true"));
  const names = () => within(bar).getAllByRole("tab").map((tab) => tab.textContent);
  return { router, bar, first, second, names };
}

test("a aba muda de lugar pelo menu e pelo teclado", async () => {
  const { second, names } = await twoTabs();
  fireEvent.keyDown(document.body, { key: "PageUp", code: "PageUp", altKey: true, shiftKey: true });
  await waitFor(() => expect(names()).toEqual(["Refatorar API", "Corrigir login"]));
  fireEvent.contextMenu(second);
  expect((await screen.findByRole("menuitem", { name: "Mover para a esquerda" })).getAttribute("aria-disabled")).toBe("true");
  fireEvent.click(screen.getByRole("menuitem", { name: "Mover para a direita" }));
  await waitFor(() => expect(names()).toEqual(["Corrigir login", "Refatorar API"]));
});

test("a lista de abas abre pelo atalho, busca pelo nome e vai para a escolhida", async () => {
  const { router } = await twoTabs();
  // Com tudo à vista, o botão não ocupa espaço.
  expect(screen.queryByRole("button", { name: "Buscar nas abas abertas" })).toBeNull();
  fireEvent.keyDown(document.body, { key: "A", code: "KeyA", altKey: true, shiftKey: true });
  const search = await screen.findByRole("combobox", { name: "Buscar abas" });
  fireEvent.input(search, { target: { value: "login" } });
  // A tela tem outras listas de opções: só as desta.
  const list = within(screen.getByRole("dialog", { name: "Buscar nas abas abertas" }));
  await waitFor(() => expect(list.getAllByRole("option").map((option) => option.textContent)).toEqual(["Corrigir login"]));
  fireEvent.click(list.getByRole("option"));
  await waitFor(() => expect(router.state.location.pathname).toBe("/tasks/task-a"));
  await waitFor(() => expect(screen.queryByRole("combobox", { name: "Buscar abas" })).toBeNull());
});

test("a aba solta à direita da tela abre ao lado, e no resto da tela só muda a ordem", async () => {
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    if (this.querySelector(":scope > [data-workbench-main]")) return new DOMRect(0, 100, 1000, 700);
    const tabs = [...(this.closest("[role=tablist]")?.querySelectorAll("[data-tab-key]") ?? [])];
    return new DOMRect(Math.max(0, tabs.indexOf(this)) * 100, 0, 100, 32);
  });
  const { router, first, second, names } = await twoTabs();
  const pointer = { pointerId: 1, pointerType: "mouse", button: 0 };
  const drag = (tab: HTMLElement, x: number, y: number) => {
    tab.setPointerCapture = vi.fn();
    fireEvent.pointerDown(tab, { ...pointer, clientX: 10, clientY: 10 });
    fireEvent.pointerMove(tab, { ...pointer, clientX: x, clientY: y });
    return () => fireEvent.pointerUp(tab, { ...pointer, clientX: x, clientY: y });
  };
  // Sobre a direita, a prévia aparece e a barra volta ao que era.
  let release = drag(first, 900, 400);
  expect(document.querySelector("[data-split-preview]")).not.toBeNull();
  expect(first.closest<HTMLElement>("[data-tab-key]")!.style.transform).toBe("");
  release();
  expect(await screen.findByRole("region", { name: "Abrir ao lado" })).toBeTruthy();
  expect(document.querySelector("[data-split-preview], [data-drag-preview]")).toBeNull();
  expect(names()).toEqual(["Corrigir login", "Refatorar API"]);
  expect(router.state.location.pathname).toBe("/tasks/task-b");

  // A aba da visão principal: a que estava ao lado toma o lugar dela.
  drag(second, 900, 400)();
  await waitFor(() => expect(router.state.location.pathname).toBe("/tasks/task-a"));
  expect(JSON.parse(localStorage.getItem("av.workbenchTabs")!).splitKey).toBe("/tasks/task-b");

  release = drag(first, 400, 400);
  expect(document.querySelector("[data-split-preview]")).toBeNull();
  release();
  await waitFor(() => expect(names()).toEqual(["Refatorar API", "Corrigir login"]));
});

test("a tela dividida mostra o nome da sessão e do quadro, como a aba", async () => {
  vi.spyOn(api, "sessions").mockResolvedValue({
    sessions: [{ id: "0a1b2c3d-sessao", agent: "codex", title: "Investigar a lentidão", cwd: project.path, updated_at_ms: 1, project_id: "p1" }], unreadable: 0,
  } as never);
  vi.spyOn(api, "sessionConversation").mockResolvedValue([]);
  renderApp(["/tasks/task-a"]);
  await screen.findByRole("heading", { name: "Corrigir login" });
  vi.stubGlobal("matchMedia", (query: string) => ({ matches: query === "(min-width: 720px)", media: query, addEventListener() {}, removeEventListener() {} }));
  const beside = (key: string) => act(() => {
    workbenchTabs.syncRoute(key);
    workbenchTabs.syncRoute("/tasks/task-a");
    workbenchTabs.openSplit(key);
  });
  beside("/sessions/codex/0a1b2c3d-sessao");
  const header = async () => (await screen.findByRole("region", { name: "Abrir ao lado" })).querySelector("header")!;
  await waitFor(async () => expect((await header()).textContent).toContain("Investigar a lentidão"));
  beside("/board/p1");
  await waitFor(async () => expect((await header()).textContent).toContain("meu app · Quadro"));
});

test("com a tela dividida, Ctrl+F busca na conversa que tem o foco", async () => {
  renderApp(["/tasks/task-a"]);
  await screen.findByRole("heading", { name: "Corrigir login" });
  vi.stubGlobal("matchMedia", (query: string) => ({ matches: query === "(min-width: 720px)", media: query, addEventListener() {}, removeEventListener() {} }));
  // A do lado é a última a montar.
  act(() => {
    workbenchTabs.syncRoute("/tasks/task-b");
    workbenchTabs.syncRoute("/tasks/task-a");
    workbenchTabs.openSplit("/tasks/task-b");
  });
  const side = await screen.findByRole("region", { name: "Abrir ao lado" });
  const main = document.querySelector<HTMLElement>("[data-workbench-main]")!;
  await waitFor(() => expect(side.querySelector("textarea")).toBeTruthy());
  const findIn = async (pane: HTMLElement) => {
    const field = pane.querySelector<HTMLTextAreaElement>("textarea")!;
    act(() => field.focus());
    fireEvent.keyDown(field, { key: "f", code: "KeyF", ctrlKey: true });
    const bar = await within(pane).findByRole("search", { name: "Buscar na conversa" });
    expect(screen.getAllByRole("search", { name: "Buscar na conversa" })).toHaveLength(1);
    fireEvent.keyDown(within(bar).getByRole("textbox"), { key: "Escape" });
  };
  await findIn(main);
  await findIn(side);
});

test("as setas andam pelas abas sem abrir nada até a escolha", async () => {
  const { router } = renderApp(["/"]);
  const bar = await screen.findByRole("tablist", { name: "Abas abertas" });
  await router.navigate({ to: "/tasks/$taskId", params: { taskId: taskA.id } });
  const first = await within(bar).findByRole("tab", { name: "Corrigir login" });
  await router.navigate({ to: "/tasks/$taskId", params: { taskId: taskB.id } });
  const second = await within(bar).findByRole("tab", { name: "Refatorar API" });
  await waitFor(() => expect(second.getAttribute("aria-selected")).toBe("true"));
  // Uma parada só no Tab: a aba atual.
  expect([first.tabIndex, second.tabIndex]).toEqual([-1, 0]);

  second.focus();
  fireEvent.keyDown(second, { key: "ArrowLeft" });
  expect(document.activeElement).toBe(first);
  expect(router.state.location.pathname).toBe("/tasks/task-b");
  // O Enter num botão chega como clique, que o jsdom não gera sozinho.
  fireEvent.click(first);
  await waitFor(() => expect(router.state.location.pathname).toBe("/tasks/task-a"));
});

test("o menu da aba cria um grupo, que ganha nome e cor, recolhe e se desfaz", async () => {
  const { first, bar, names } = await twoTabs();
  fireEvent.contextMenu(first);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Adicionar a um novo grupo" }));
  // O editor abre com o campo do nome, como no navegador.
  fireEvent.input(await screen.findByRole("textbox", { name: "Nome do grupo" }), { target: { value: "Loja" } });
  fireEvent.click(screen.getByRole("button", { name: "Rosa" }));
  expect(screen.getByRole("button", { name: "Rosa" }).getAttribute("aria-pressed")).toBe("true");
  fireEvent.keyDown(screen.getByRole("textbox", { name: "Nome do grupo" }), { key: "Enter" });
  await waitFor(() => expect(screen.queryByRole("textbox", { name: "Nome do grupo" })).toBeNull());

  const chip = within(bar).getByRole("button", { name: "Grupo Loja, 1 aba" });
  fireEvent.click(chip);
  expect(chip.getAttribute("aria-expanded")).toBe("false");
  expect(names()).toEqual(["Refatorar API"]);

  // Outra aba entra no grupo recolhido e continua à vista por ser a da tela.
  fireEvent.contextMenu(within(bar).getByRole("tab", { name: "Refatorar API" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Adicionar ao grupo" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Loja" }));
  await waitFor(() => expect(within(bar).getByRole("button", { name: "Grupo Loja, 2 abas" })).toBeTruthy());
  expect(names()).toEqual(["Refatorar API"]);

  fireEvent.contextMenu(within(bar).getByRole("button", { name: "Grupo Loja, 2 abas" }));
  fireEvent.click(await screen.findByRole("button", { name: "Desagrupar" }));
  await waitFor(() => expect(names()).toEqual(["Corrigir login", "Refatorar API"]));
  expect(within(bar).queryByRole("button", { name: /^Grupo/ })).toBeNull();
});

test("a aba de nome longo encolhe e tem teto de 40rem, não mais 320 px", async () => {
  const longTitle = "Corrigir o login quando a sessão expira no meio do envio";
  const longTask: Task = { ...taskA, title: longTitle };
  vi.spyOn(api, "tasks").mockResolvedValue([longTask, taskB]);
  vi.spyOn(api, "task").mockResolvedValue(longTask);
  vi.spyOn(api, "taskTree").mockResolvedValue([longTask]);

  renderApp(["/tasks/task-a"]);
  const bar = await screen.findByRole("tablist", { name: "Abas abertas" });
  const tab = await within(bar).findByRole("tab", { name: longTitle });
  const wrap = tab.closest<HTMLElement>("[data-tab-key]")!;

  // O jsdom não calcula layout: as classes dizem que a aba pode encolher e qual é o teto do nome.
  expect(wrap.className).toMatch(/\bshrink!/);
  expect(tab.className).not.toMatch(/\bmax-w-80!?\b/);
  expect(tab.className).toMatch(/\bmax-w-\[40rem\]!/);
});
