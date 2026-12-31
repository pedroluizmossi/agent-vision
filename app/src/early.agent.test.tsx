import { readFileSync } from "node:fs";
import { act, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, resetDaemonAuth, type Project } from "@/api";
import { dropEarly, takeEarlyResponse, takeEarlySocket } from "@/lib/early";
import { keys } from "@/lib/daemon/cache";
import { revealWhenReady, warmCache } from "@/lib/opening";
import { axis, OPENING_LINES } from "@/lib/opening-lines";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

// O vitest roda com a raiz em `app/`.
const script = readFileSync("public/boot.js", "utf8");
const root = document.documentElement;
const json = (value: unknown) => new Response(JSON.stringify(value));
/** O que o daemon responde, no formato de cada rota. */
function answer(url: string): unknown {
  if (url.endsWith("/projects")) return [{ id: "p1", name: "Meu projeto", path: "/tmp/p1", created_at: "2026-01-01T00:00:00Z", defaults: {} }];
  if (url.includes("/counts")) return taskCountsDefaults;
  if (url.endsWith("/sessions")) return { sessions: [], unreadable: 0 };
  if (url.endsWith("/work")) return { items: [], executions: [], links: [] };
  return [];
}

class FakeSocket {
  static all: FakeSocket[] = [];
  readyState = 0;
  sent: string[] = [];
  onopen?: () => void;
  onmessage?: (m: { data: string }) => void;
  onclose?: () => void;
  constructor(readonly url: string, readonly protocols: string[]) { FakeSocket.all.push(this); }
  open() { this.readyState = 1; this.onopen?.(); }
  emit(message: unknown) { this.onmessage?.({ data: JSON.stringify(message) }); }
  send(text: string) { this.sent.push(text); }
  close() { this.readyState = 3; }
}

/** Responde quando o daemon atende. */
let answers: () => Promise<boolean>;
const fetched = vi.fn<(url: string, init?: RequestInit) => Promise<Response>>();
const PROJECT = [expect.objectContaining({ id: "p1" })];
const paths = () => fetched.mock.calls.map(([url]) => url.replace("http://127.0.0.1:7317/api", ""));

async function boot() {
  new Function(script)();
  await act(async () => {});
  return FakeSocket.all.at(-1)!;
}

beforeEach(() => {
  FakeSocket.all = [];
  answers = async () => false;
  fetched.mockReset().mockImplementation(async (url) => json(answer(url)));
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.stubGlobal("fetch", fetched);
  vi.stubGlobal("__TAURI__", { core: { invoke: vi.fn(async (command: string) => {
    if (command === "daemon_token") return "segredo";
    return command === "daemon_embedded" ? answers() : undefined;
  }) } });
  resetDaemonAuth();
});

afterEach(() => {
  delete (window as Window & { __AV_EARLY__?: unknown }).__AV_EARLY__;
  root.removeAttribute("data-av-opening");
  resetDaemonAuth();
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("no navegador, o script de abertura não faz nada", async () => {
  vi.stubGlobal("__TAURI__", undefined);
  new Function(script)();
  expect(FakeSocket.all).toHaveLength(0);
  expect(root.hasAttribute("data-av-opening")).toBe(false);
});

test("os pedidos só saem depois de o WebSocket abrir, com o token", async () => {
  const socket = await boot();
  expect(socket.protocols).toEqual(["av.v1", "av.token.segredo"]);
  expect(fetched).not.toHaveBeenCalled();
  socket.open();
  expect(paths()).toContain("/projects");
  expect(fetched.mock.calls[0]![1]).toEqual({ headers: { Authorization: "Bearer segredo" } });
});

/** O daemon ainda está abrindo; devolve o que o faz atender. */
function slowDaemon() {
  let up = () => {};
  const answered = new Promise<boolean>((resolve) => { up = () => resolve(false); });
  answers = () => answered;
  return () => act(async () => up());
}

test("com o daemon ainda subindo, a conexão espera ele atender", async () => {
  const up = slowDaemon();
  await boot();
  expect(FakeSocket.all).toHaveLength(0);
  await up();
  expect(FakeSocket.all).toHaveLength(1);
});

test("se o app montar antes de o daemon atender, a conexão é uma só", async () => {
  mockDaemon();
  const up = slowDaemon();
  await boot();
  renderApp();
  await screen.findByText("conectando…");
  expect(FakeSocket.all).toHaveLength(0);
  await up();
  expect(FakeSocket.all).toHaveLength(1);
  await act(async () => FakeSocket.all[0]!.open());
  await screen.findByText("conectado");
  // Os pedidos são os do app: o que o `boot.js` pedisse agora ficaria guardado, envelhecendo.
  expect(takeEarlyResponse("/projects")).toBeUndefined();
});

test("cada resposta adiantada serve um pedido só, e a que sobrou é descartada", async () => {
  (await boot()).open();
  fetched.mockClear();
  expect(await api.projects()).toEqual(PROJECT);
  expect(fetched).not.toHaveBeenCalled();
  await api.projects();
  expect(paths()).toEqual(["/projects"]);
  dropEarly();
  expect(takeEarlyResponse("/agents")).toBeUndefined();
});

test("se a resposta adiantada falhou, o pedido normal sai", async () => {
  fetched.mockRejectedValueOnce(new TypeError("sem rede"));
  (await boot()).open();
  expect(await api.projects()).toEqual(PROJECT);
});

test("um WebSocket que já caiu não é aproveitado", async () => {
  const socket = await boot();
  socket.open();
  socket.close();
  expect(takeEarlySocket()).toBeUndefined();
});

test("o que decide a forma da tela já está no cache antes do primeiro desenho", async () => {
  vi.restoreAllMocks();
  const qc = new QueryClient();
  await warmCache(qc, 1_000);
  // Sem nada adiantado, o app não espera.
  expect(fetched).not.toHaveBeenCalled();
  (await boot()).open();
  const asked = fetched.mock.calls.length;
  await warmCache(qc, 1_000);
  expect(qc.getQueryData(keys.projects)).toEqual(PROJECT);
  expect(qc.getQueryData(keys.dashboard)).toEqual([]);
  expect(fetched.mock.calls.length).toBe(asked);
});

test("a página aparece quando as consultas do primeiro desenho respondem, ou no fim do prazo", async () => {
  const qc = new QueryClient();
  let reply: (value: unknown) => void = () => {};
  root.setAttribute("data-av-opening", "");
  void qc.prefetchQuery({ queryKey: ["a"], queryFn: () => new Promise((resolve) => { reply = resolve; }) });
  const revealed = revealWhenReady(qc, 10_000);
  await new Promise((resolve) => setTimeout(resolve, 30));
  expect(root.hasAttribute("data-av-opening")).toBe(true);
  reply([]);
  await revealed;
  expect(root.hasAttribute("data-av-opening")).toBe(false);

  root.setAttribute("data-av-opening", "");
  void qc.prefetchQuery({ queryKey: ["b"], queryFn: () => new Promise(() => {}) });
  await revealWhenReady(qc, 20);
  expect(root.hasAttribute("data-av-opening")).toBe(false);
});

test("a página não aparece antes do primeiro desenho, mesmo com o prazo vencido", async () => {
  const mount = document.body.appendChild(document.createElement("div"));
  mount.id = "root";
  root.setAttribute("data-av-opening", "");
  const revealed = revealWhenReady(new QueryClient(), 1);
  await new Promise((resolve) => setTimeout(resolve, 60));
  expect(root.hasAttribute("data-av-opening")).toBe(true);
  mount.append("pronto");
  await revealed;
  expect(root.hasAttribute("data-av-opening")).toBe(false);
  mount.remove();
});

test("a janela só é pedida depois do CSS", async () => {
  const invoke = (window as unknown as { __TAURI__: { core: { invoke: ReturnType<typeof vi.fn> } } }).__TAURI__.core.invoke;
  const sheet = document.head.appendChild(document.createElement("link"));
  sheet.rel = "stylesheet";
  await boot();
  document.dispatchEvent(new Event("readystatechange"));
  expect(invoke).not.toHaveBeenCalledWith("page_ready");
  sheet.dispatchEvent(new Event("load"));
  expect(invoke).toHaveBeenCalledWith("page_ready");
  sheet.remove();
});

const lines = () => [...document.querySelectorAll<HTMLElement>(".av-opening > div")];

test("um painel fica preso à borda mais próxima, e o que ocupa a janela estica com ela", () => {
  expect(axis(0, 1280, 1280)).toEqual([0, null, 0]);
  expect(axis(40, 320, 1280)).toEqual([40, 280, null]);
  expect(axis(1240, 1280, 1280)).toEqual([null, 40, 0]);
});

test("as linhas se desenham onde foram medidas e somem quando a tela entra", async () => {
  localStorage.setItem(OPENING_LINES, JSON.stringify([
    { x: [0, null, 0], y: [0, 49, null], border: [0, 0, 1, 0], radius: 0 },
    { x: [40, 280, null], y: [55, null, 6], border: [1, 1, 1, 1], radius: 6 },
  ]));
  await boot();
  document.dispatchEvent(new Event("readystatechange"));
  const [header, side] = lines();
  expect(header!.style.cssText).toContain("height: 49px");
  expect((header!.firstElementChild as HTMLElement).style.borderWidth).toBe("0px 0px 1px");
  expect(side!.style.width).toBe("280px");
  // O painel lateral desce; o cabeçalho corre para o lado.
  expect([header, side].map((line) => line!.hasAttribute("data-down"))).toEqual([false, true]);
  await revealWhenReady(new QueryClient(), 20);
  expect(document.querySelector(".av-opening")).toBeNull();
});

test("medidas estragadas não quebram a abertura", async () => {
  for (const bad of ["{", "3", "[null]", '[{"x":["url(x)",null,0],"y":[0,1,null],"border":["9;color:red"],"radius":"a"}]']) {
    localStorage.setItem(OPENING_LINES, bad);
    await boot();
    document.dispatchEvent(new Event("readystatechange"));
    expect(document.body.innerHTML).not.toContain("url(");
    expect(document.body.innerHTML).not.toContain("color");
    document.querySelector(".av-opening")?.remove();
  }
});

const project = (id: string, name: string) => ({ id, name, path: `/tmp/${id}`, created_at: "2026-01-01T00:00:00Z", defaults: {} }) as unknown as Project;

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/"] }))} />
    </QueryClientProvider>,
  );
}

function mockDaemon() {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  return vi.spyOn(api, "projects").mockResolvedValue([project("p1", "Meu projeto")]);
}

test("o app assume a conexão adiantada sem reler tudo, e não perde o que chegou antes dele", async () => {
  const projects = mockDaemon();
  const socket = await boot();
  socket.open();
  socket.emit({ kind: "projects_changed" });
  renderApp();
  await screen.findAllByText("Meu projeto");
  expect(FakeSocket.all).toHaveLength(1);
  expect(socket.sent.some((text) => text.includes("watch"))).toBe(true);
  // Um aviso novo ainda chega pela mesma conexão.
  const before = projects.mock.calls.length;
  await act(async () => socket.emit({ kind: "projects_changed" }));
  await waitFor(() => expect(projects.mock.calls.length).toBeGreaterThan(before));
});

test("sem resposta do daemon, a lateral mostra que está carregando, e não que não há projetos", async () => {
  mockDaemon().mockReturnValue(new Promise(() => {}));
  renderApp();
  expect(await screen.findByRole("status", { name: "Carregando projetos…" })).toBeTruthy();
  expect(screen.queryByText("Nenhum projeto com esses filtros.")).toBeNull();
});

// Um caminho que o app deixou de pedir seria um pedido à toa em toda abertura.
test("a abertura usa todos os caminhos adiantados", async () => {
  const socket = await boot();
  socket.open();
  // Os `api.*` que `test/setup.ts` troca respondem sem passar pelo `fetch`.
  vi.restoreAllMocks();
  const early = (window as Window & { __AV_EARLY__?: { responses: Record<string, Promise<Response>> } }).__AV_EARLY__!;
  expect(Object.keys(early.responses).length).toBeGreaterThan(10);
  renderApp();
  await waitFor(() => expect(Object.keys(early.responses)).toEqual([]));
});
