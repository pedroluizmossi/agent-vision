import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, onTestFinished, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { runAction } from "@/lib/actions";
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
