import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Service } from "@/api";
import { SERVICES_KEY } from "@/lib/services";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

// O xterm não roda no jsdom.
vi.mock("@/components/TerminalView", () => ({
  TerminalScreen: ({ label }: { label: string }) => <div role="img" aria-label={label} />,
  TerminalPage: () => null,
}));

const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };
const agent = createAgent();

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/"] }))} />
    </QueryClientProvider>,
  );
  return client;
}

const stripe = (name: string) => within(screen.getByRole("group", { name }));
const menu = async (title: string) => {
  fireEvent.click(screen.getByRole("button", { name: `Opções da janela ${title}` }));
  return screen.findByRole("menu");
};

test("o botão de Serviços mostra a contagem de serviços rodando e acompanha as mudanças", async () => {
  const service: Service = {
    id: "s1", project_id: project.id, name: "API", command: "pnpm dev", cwd: "", env: {},
    created_at: project.created_at, updated_at: project.created_at, status: "running",
    exit_code: null, pid: 10, port: null, started_at: project.created_at, started_by: null,
  };
  const active = [service, { ...service, id: "s2", project_id: "p2", status: "ready" }] satisfies Service[];
  vi.mocked(api.services).mockResolvedValue([...active,
    { ...service, id: "s3", status: "starting" },
    { ...service, id: "s4", status: "stopped", pid: null },
  ]);
  const client = renderApp();
  await screen.findByRole("heading", { name: "Visão geral" });
  const bottom = stripe("Embaixo");
  const button = await bottom.findByRole("button", { name: "Serviços: 2 serviços rodando" });
  expect(within(button).getByText("2")).toBeTruthy();
  const tooltip = document.getElementById(button.getAttribute("aria-describedby") ?? "");
  expect(tooltip?.textContent).toContain("2 serviços rodando");

  client.setQueryData<Service[]>(SERVICES_KEY, [service]);
  await bottom.findByRole("button", { name: "Serviços: 1 serviço rodando" });
  expect(within(button).getByText("1")).toBeTruthy();
  client.setQueryData<Service[]>(SERVICES_KEY, [{ ...service, status: "stopped", pid: null }]);
  expect(await bottom.findByRole("button", { name: "Serviços" })).toBe(button);
  expect(button.textContent).toBe("");
});

test("as janelas mudam de posição pelo menu e pela faixa, e a tela atual nunca remonta", async () => {
  renderApp();
  const heading = await screen.findByRole("heading", { name: "Visão geral" });
  expect(stripe("Esquerda").getByRole("button", { name: "Projetos" }).getAttribute("aria-pressed")).toBe("true");

  // Projetos para a direita.
  await menu("Projetos");
  fireEvent.click(await screen.findByRole("menuitem", { name: "Mover para" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Direita" }));
  await waitFor(() => expect(stripe("Direita").getByRole("button", { name: "Projetos" })).toBeTruthy());
  expect(stripe("Esquerda").queryByRole("button", { name: "Projetos" })).toBeNull();
  expect(screen.getByRole("complementary", { name: "Projetos" })).toBeTruthy();
  expect(JSON.parse(localStorage.getItem("av.layout.windows")!).windows.projects.anchor).toBe("right");

  // Restaurar o painel pela faixa mantém a visão geral montada.
  fireEvent.click(stripe("Embaixo").getByRole("button", { name: "Chats e terminais" }));
  const region = await screen.findByRole("region", { name: "Painel" });
  fireEvent.click(within(region).getByRole("button", { name: "Ocupar a janela" }));
  await waitFor(() => expect(screen.queryByRole("heading", { name: "Visão geral" })).toBeNull());
  fireEvent.click(stripe("Embaixo").getByRole("button", { name: "Chats e terminais" }));
  expect(await screen.findByRole("heading", { name: "Visão geral" })).toBe(heading);
  const restored = screen.getByRole("region", { name: "Painel" });
  expect(within(restored).getByRole("button", { name: "Ocupar a janela" })).toBeTruthy();
  fireEvent.click(stripe("Embaixo").getByRole("button", { name: "Chats e terminais" }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Painel" })).toBeNull());
  expect(screen.getByRole("heading", { name: "Visão geral" })).toBe(heading);
});

test("arrastar o botão da faixa muda a posição, solta na tela já abre e Esc desiste", async () => {
  const box = (left: number, top: number, right: number, bottom: number) => new DOMRect(left, top, right - left, bottom - top);
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    if (this.classList.contains("av-workbench")) return box(0, 100, 1080, 900);
    if (this.dataset.stripe) return this.dataset.stripe === "left" ? box(0, 100, 40, 900) : box(1040, 100, 1080, 900);
    if (this.dataset.stripeGroup) return this.dataset.stripeGroup === "bottom" ? box(0, 830, 40, 900) : box(0, 100, 40, 140);
    const group = this.closest<HTMLElement>("[data-stripe-group]");
    if (!group || !this.dataset.stripeButton) return box(0, 0, 0, 0);
    const top = (group.dataset.stripeGroup === "bottom" ? 830 : 104) + [...group.querySelectorAll("[data-stripe-button]")].indexOf(this) * 36;
    return box(4, top, 36, top + 32);
  });
  renderApp();
  await screen.findByRole("heading", { name: "Visão geral" });
  const mouse = { pointerId: 1, pointerType: "mouse", button: 0 };
  const saved = () => JSON.parse(localStorage.getItem("av.layout.windows") ?? "{}").windows;
  const drag = (name: string, from: string, x: number, y: number) => {
    const button = stripe(from).getByRole("button", { name });
    button.setPointerCapture = vi.fn();
    fireEvent.pointerDown(button, { ...mouse, clientX: 20, clientY: 850 });
    fireEvent.pointerMove(button, { ...mouse, clientX: x, clientY: y });
    return () => {
      fireEvent.pointerUp(button, { ...mouse, clientX: x, clientY: y });
      fireEvent.click(button, { detail: 1 });
    };
  };

  // No vazio da faixa esquerda, longe de qualquer botão. A janela fechada continua fechada, e o clique de soltar não a abre.
  let release = drag("Serviços", "Embaixo", 20, 400);
  expect(document.querySelector("[data-stripe-group=left] [data-drop-line]")).not.toBeNull();
  release();
  await waitFor(() => expect(stripe("Esquerda").getAllByRole("button").map((b) => b.getAttribute("aria-label"))).toEqual(["Projetos", "Serviços"]));
  expect(stripe("Esquerda").getByRole("button", { name: "Serviços" }).getAttribute("aria-pressed")).toBe("false");
  expect(document.querySelector("[data-drop-line], [data-drag-preview]")).toBeNull();

  // Esc desiste.
  release = drag("Serviços", "Esquerda", 900, 400);
  expect(document.querySelector("[data-drop-preview=right]")).not.toBeNull();
  fireEvent.keyDown(stripe("Esquerda").getByRole("button", { name: "Serviços" }), { key: "Escape" });
  expect(document.querySelector("[data-drop-preview]")).toBeNull();
  release();
  expect(saved().services.anchor).toBe("left");

  // Perto da borda direita da tela: muda e abre.
  drag("Serviços", "Esquerda", 900, 400)();
  await waitFor(() => expect(stripe("Direita").getByRole("button", { name: "Serviços" }).getAttribute("aria-pressed")).toBe("true"));
  expect(saved().services.anchor).toBe("right");

  // No meio da tela, nada muda.
  drag("Chats e terminais", "Embaixo", 540, 400)();
  expect(saved().console.anchor).toBe("bottom");
});

test("atalhos das janelas: Alt+número alterna, Shift+Esc esconde a do foco e Ctrl+Shift+F12 esconde todas", async () => {
  renderApp();
  await screen.findByRole("heading", { name: "Visão geral" });

  fireEvent.keyDown(document.body, { key: "¡", code: "Digit1", altKey: true });
  await waitFor(() => expect(screen.queryByRole("complementary", { name: "Projetos" })).toBeNull());
  fireEvent.keyDown(document.body, { key: "™", code: "Digit2", altKey: true });
  const region = await screen.findByRole("region", { name: "Painel" });
  // Abrir pelo teclado leva o foco para dentro da janela.
  await waitFor(() => expect(region.contains(document.activeElement)).toBe(true));
  fireEvent.keyDown(document.activeElement!, { key: "Escape", shiftKey: true });
  await waitFor(() => expect(screen.queryByRole("region", { name: "Painel" })).toBeNull());
  // O foco volta para a tela atual.
  await waitFor(() => expect(document.activeElement?.hasAttribute("data-workbench-main")).toBe(true));

  fireEvent.keyDown(document.body, { key: "¡", code: "Digit1", altKey: true });
  expect(await screen.findByRole("complementary", { name: "Projetos" })).toBeTruthy();
  fireEvent.keyDown(document.body, { key: "F12", ctrlKey: true, shiftKey: true });
  await waitFor(() => expect(screen.queryByRole("complementary", { name: "Projetos" })).toBeNull());
  fireEvent.keyDown(document.body, { key: "F12", ctrlKey: true, shiftKey: true });
  expect(await screen.findByRole("complementary", { name: "Projetos" })).toBeTruthy();
});

test("a ajuda flutua por padrão, encaixa à direita pelo menu e o Esc a fecha só flutuando", async () => {
  renderApp();
  await screen.findByRole("heading", { name: "Visão geral" });
  const help = stripe("Direita").getByRole("button", { name: "Perguntar ao assistente" });
  expect(help.getAttribute("aria-pressed")).toBe("false");
  act(() => help.focus());
  expect((await screen.findByRole("tooltip")).textContent).toMatch(/Perguntar ao assistente.*Alt\+3/);

  const opened = await agent.act({ steps: [{ ref: "Perguntar ao assistente", action: "press" }] });
  expect(opened.ok, opened.error?.message).toBe(true);
  const floating = await screen.findByRole("region", { name: "Assistente" });
  expect(help.getAttribute("aria-pressed")).toBe("true");
  expect(floating.style.width).toBe("416px");

  await menu("Assistente");
  fireEvent.click(await screen.findByRole("menuitem", { name: "Encaixar" }));
  const docked = await screen.findByRole("region", { name: "Assistente" });
  await waitFor(() => expect(docked.style.width).toBe(""));
  expect(screen.getByRole("separator", { name: "Redimensionar Assistente" })).toBeTruthy();
  // Encaixada, o Esc só devolve o foco para a tela atual.
  fireEvent.keyDown(within(docked).getByRole("textbox", { name: "Pergunta" }), { key: "Escape" });
  await waitFor(() => expect(document.activeElement?.hasAttribute("data-workbench-main")).toBe(true));
  expect(screen.getByRole("region", { name: "Assistente" })).toBeTruthy();

  await menu("Assistente");
  fireEvent.click(await screen.findByRole("menuitem", { name: "Flutuar" }));
  const again = await screen.findByRole("region", { name: "Assistente" });
  fireEvent.keyDown(within(again).getByRole("textbox", { name: "Pergunta" }), { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("region", { name: "Assistente" })).toBeNull());
  expect(help.getAttribute("aria-pressed")).toBe("false");
});

test("a dica da faixa informa se o clique abre, esconde ou restaura o painel", async () => {
  renderApp();
  await screen.findByRole("heading", { name: "Visão geral" });
  const button = stripe("Embaixo").getByRole("button", { name: "Chats e terminais" });
  const hint = () => document.getElementById(button.getAttribute("aria-describedby")!)?.textContent;
  expect(hint()).toContain("Abrir chats e terminais (Ctrl+J)");
  fireEvent.click(button);
  expect(hint()).toContain("Esconder painel (Ctrl+J)");
  fireEvent.click(screen.getByRole("button", { name: "Ocupar a janela" }));
  expect(hint()).toBe("Restaurar painel encaixado");
  fireEvent.click(button);
  expect(hint()).toContain("Esconder painel (Ctrl+J)");
});

test("a documentação da janela abre o guia do painel, busca outro guia e volta sem trocar a tela", async () => {
  renderApp();
  const home = await screen.findByRole("heading", { name: "Visão geral" });
  await menu("Projetos");
  fireEvent.click(await screen.findByRole("menuitem", { name: "Documentação" }));
  const docs = within(await screen.findByRole("dialog", { name: "Documentação" }));
  await docs.findByRole("heading", { name: "Visão do projeto" });
  const field = docs.getByRole("searchbox", { name: "Buscar guia" });
  fireEvent.change(field, { target: { value: "servicos" } });
  fireEvent.keyDown(field, { key: "Enter" });
  await docs.findByRole("heading", { name: "Serviços" });
  fireEvent.click(docs.getByRole("button", { name: "Página anterior" }));
  await docs.findByRole("heading", { name: "Visão do projeto" });
  fireEvent.click(docs.getByRole("button", { name: "Fechar documentação" }));
  expect(await screen.findByRole("heading", { name: "Visão geral" })).toBe(home);
});

test("o Esc que cancela uma composição (IME) não fecha a janela que flutua", async () => {
  renderApp();
  await screen.findByRole("heading", { name: "Visão geral" });
  await agent.act({ steps: [{ ref: "Perguntar ao assistente", action: "press" }] });
  const floating = await screen.findByRole("region", { name: "Assistente" });
  fireEvent.keyDown(within(floating).getByRole("textbox", { name: "Pergunta" }), { key: "Escape", isComposing: true });
  expect(screen.getByRole("region", { name: "Assistente" })).toBeTruthy();
});
