import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, RouterProvider } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const base: Task = { ...taskDefaults,
  id: "aaaaaaaa-2222-3333-4444-555555555555", agent: "codex", prompt: "migrar o banco", cwd: "/p", role: null, model: null,
  autonomy: "full", status: "running", created_at: "2026-11-24T00:00:00Z", started_at: new Date().toISOString(), finished_at: null,
  exit_code: null, session_id: null, cost_usd: 0.12, summary: null, retry_of: null, turns: 1,
};
const sub: Task = { ...base, id: "bbbbbbbb-2222-3333-4444-555555555555", prompt: "revisar a migração", role: "Revisor", cost_usd: null, parent_id: base.id, root_id: base.id };
const asks: Task = { ...sub, id: "cccccccc-2222-3333-4444-555555555555", role: "Pede", waiting: "permission" };
const ended: Task = { ...base, id: "dddddddd-2222-3333-4444-555555555555", prompt: "já terminou", status: "completed", finished_at: new Date().toISOString() };

function setup(tasks: Task[]) {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  localStorage.setItem("av.live.layout", JSON.stringify("canvas"));
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ width: 1300, height: 800, top: 0, left: 0, right: 1300, bottom: 800, x: 0, y: 0, toJSON: () => ({}) });
  vi.spyOn(api, "tasks").mockResolvedValue(tasks);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  for (const name of ["projects", "agents", "activeSessions", "activity", "recentEvents", "events", "taskTree", "taskSubagents"] as const) vi.spyOn(api, name).mockResolvedValue([] as never);
  vi.spyOn(api, "commsTree").mockImplementation(async (root) => ({ root, nodes: [], messages: [], truncated: false }));
  vi.stubGlobal("WebSocket", class { send = vi.fn(); close = vi.fn(); });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/live"] }));
  return render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><RouterProvider router={router} /></QueryClientProvider>);
}

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const node = (id: string) => document.querySelector<HTMLElement>(`.react-flow__node[data-id="${id}"]`);
const card = (task: Task) => node(`task:${task.id}`)!;
const spot = (task: Task) => card(task).style.transform;
const box = (task: Task) => card(task).querySelector<HTMLElement>("[style*='--chat']")!;
const ready = () => waitFor(() => expect(card(sub)).toBeTruthy());
const options = async () => {
  fireEvent.click(screen.getByRole("button", { name: "Exibição", hidden: true }));
  return within(await screen.findByRole("dialog", { name: "Exibição" }));
};
const saved = () => JSON.parse(localStorage.getItem("av.live.view")!);

test("Exibição muda o cartão, as cores e o que aparece, na hora, e volta ao padrão", async () => {
  setup([base, sub, ended]);
  await ready();
  expect(card(base).textContent).toContain("migrar o banco");
  expect(box(base).style.height).toBe("176px");
  expect(node(`task:${ended.id}`)).toBeTruthy();
  const box1 = await options();

  fireEvent.click(box1.getByRole("radio", { name: "Mínimo" }));
  await waitFor(() => expect(box(base).style.height).toBe("77px"));
  expect(box1.getByRole("checkbox", { name: "Pedido" }).getAttribute("aria-checked")).toBe("false");
  fireEvent.click(box1.getByRole("checkbox", { name: "Mostrar o que terminou agora" }));
  await waitFor(() => expect(node(`task:${ended.id}`)).toBeNull());

  expect(box(sub).style.getPropertyValue("--chat")).toBe("var(--color-running)");
  fireEvent.click(box1.getByRole("radio", { name: "Equipe" }));
  await waitFor(() => expect(box(sub).style.getPropertyValue("--chat")).not.toBe("var(--color-running)"));
  expect(box(sub).style.getPropertyValue("--chat")).toBe(box(base).style.getPropertyValue("--chat"));
  fireEvent.click(box1.getByRole("radio", { name: "Liso" }));
  await waitFor(() => expect(document.querySelector(".react-flow__background")).toBeNull());

  fireEvent.click(box1.getByRole("button", { name: "Voltar ao padrão" }));
  await waitFor(() => expect(box(base).style.height).toBe("176px"));
  expect(document.querySelector(".react-flow__background")).toBeTruthy();
});

test("a ordem dos campos é a do cartão", async () => {
  setup([base, sub]);
  await ready();
  const text = () => card(sub).textContent!;
  await waitFor(() => expect(text().indexOf("revisar a migração")).toBeLessThan(text().indexOf("Começando")));
  fireEvent.click((await options()).getByRole("button", { name: "Mover O que faz agora ou entregou para cima" }));
  await waitFor(() => expect(text().indexOf("Começando")).toBeLessThan(text().indexOf("revisar a migração")));
});

test("por estado, cada estado é uma coluna, sem linhas e sem arrastar; no original, o que foi arrastado continua lá", async () => {
  localStorage.setItem("av.live.moved", JSON.stringify({ [`task:${base.id}`]: { x: 500, y: 0 } }));
  setup([base, sub, asks, ended]);
  await ready();
  const before = spot(base);
  const box1 = await options();
  fireEvent.click(box1.getByRole("radio", { name: "Por estado" }));
  await waitFor(() => expect(node("label:you")?.textContent).toBe("Precisa de você"));
  expect(node("label:running")?.textContent).toBe("Rodando");
  expect(node("label:done")?.textContent).toBe("Terminou");
  expect(node("user")).toBeNull();
  expect(card(base).className).not.toContain("draggable");
  expect(screen.queryByRole("button", { name: "Arrumar", hidden: true })).toBeNull();

  fireEvent.click(box1.getByRole("radio", { name: "Por equipe" }));
  await waitFor(() => expect(node(`label:task:${base.id}`)?.textContent).toBe("migrar o banco"));
  fireEvent.click(box1.getByRole("radio", { name: "Para baixo" }));
  await waitFor(() => expect(spot(base)).toBe(before));
});

test("a vista Custos apaga quem não tem custo, mas nunca quem espera o usuário, que segue com o Responder", async () => {
  setup([base, sub, asks]);
  await ready();
  fireEvent.click(screen.getByRole("radio", { name: "Custos", hidden: true }));
  await waitFor(() => expect(box(sub).dataset.faded).toBe("true"));
  expect(box(base).dataset.faded).toBeUndefined();
  expect(box(asks).dataset.faded).toBeUndefined();
  // O pedido aparece mesmo com o que ele faz agora escondido.
  expect(within(card(asks)).getByRole("status", { hidden: true })).toBeTruthy();
  expect(within(card(asks)).getByRole("button", { name: "Responder", hidden: true })).toBeTruthy();
  expect(parseInt(box(asks).style.height)).toBeGreaterThan(parseInt(box(sub).style.height));
});

test("salvar, mudar, atualizar e apagar uma vista", async () => {
  setup([base, sub]);
  await ready();
  const box1 = await options();
  fireEvent.click(box1.getByRole("radio", { name: "Para o lado" }));
  fireEvent.change(box1.getByRole("textbox", { name: "Nome da vista" }), { target: { value: " Minha " } });
  fireEvent.click(box1.getByRole("button", { name: "Salvar vista" }));
  const mine = await screen.findByRole("radio", { name: "Minha", hidden: true });
  expect(mine.getAttribute("aria-checked")).toBe("true");

  fireEvent.click(box1.getByRole("radio", { name: "Curvas" }));
  await waitFor(() => expect(mine.getAttribute("aria-checked")).toBe("false"));
  fireEvent.click(box1.getByRole("button", { name: "Atualizar Minha" }));
  await waitFor(() => expect(mine.getAttribute("aria-checked")).toBe("true"));

  fireEvent.click(screen.getByRole("radio", { name: "Tudo", hidden: true }));
  await waitFor(() => expect(saved().view.arrange).toBe("down"));
  fireEvent.click(mine);
  await waitFor(() => expect(saved().view).toMatchObject({ arrange: "right", lines: "curve" }));

  fireEvent.click(box1.getByRole("button", { name: "Apagar Minha" }));
  await waitFor(() => expect(screen.queryByRole("radio", { name: "Minha", hidden: true })).toBeNull());
  // A tela continua como estava.
  expect(saved()).toMatchObject({ saved: [], view: { arrange: "right" } });
});
