import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Project, type Service } from "@/api";
import i18n from "@/lib/i18n";
import { UserSettingsContext } from "@/lib/settings-context";
import { DEFAULT_SETTINGS } from "@/lib/user-settings";
import { ChatServers } from "@/components/ChatServers";
import { ProjectServices } from "@/components/ProjectServices";
import { ServiceProposal } from "@/components/ServiceProposal";
import "@/lib/app-actions";

const project = (id: string, name: string): Project => ({ id, name, path: `/${name}`, created_at: "2026-11-24T00:00:00Z" });
const service = (id: string, project_id: string, name: string): Service => ({
  id, project_id, name, command: "x", cwd: "", env: {}, created_at: "", updated_at: "",
  status: "stopped", exit_code: null, pid: null, port: null, started_at: null, started_by: null,
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
});

const openServers = async () => fireEvent.click(await screen.findByRole("button", { name: /^Servidores/ }));

async function setup(view: React.ReactNode, prefs: Awaited<ReturnType<typeof api.servicePrefs>> = {}, services = [service("s2", "p2", "Rest"), service("s1", "p1", "Web")]) {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "projects").mockResolvedValue([project("p1", "app"), project("p2", "api")]);
  vi.spyOn(api, "services").mockResolvedValue(services);
  vi.spyOn(api, "servicePrefs").mockResolvedValue(prefs);
  const set = vi.spyOn(api, "setServicePrefs").mockImplementation(async (id, next) => ({ [id]: next }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}>
    <UserSettingsContext.Provider value={{ ...DEFAULT_SETTINGS, detailRemember: false }}>{view}</UserSettingsContext.Provider>
  </QueryClientProvider>);
  return set;
}

test("sem escolha aparecem todos; desmarcar grava o resto, e Mostrar todos volta ao padrão", async () => {
  const set = await setup(<ProjectServices project={project("p1", "app")} />);
  const rest = await screen.findByRole("checkbox", { name: "Rest api" });
  // Os do próprio projeto vêm primeiro.
  await waitFor(() => expect(screen.getAllByRole("checkbox").map((c) => c.getAttribute("aria-checked"))).toEqual(["true", "true"]));
  expect(screen.getAllByRole("checkbox")[1]).toBe(rest);
  expect(screen.getByRole("button", { name: "Mostrar todos" }).hasAttribute("disabled")).toBe(true);
  fireEvent.click(rest);
  await waitFor(() => expect(set).toHaveBeenLastCalledWith("p1", { shown: ["s1"], create: true }));
  await waitFor(() => expect(rest.getAttribute("aria-checked")).toBe("false"));
  fireEvent.click(screen.getByRole("button", { name: "Mostrar todos" }));
  await waitFor(() => expect(set).toHaveBeenLastCalledWith("p1", { shown: null, create: true }));
});

test("desligar o cadastro pelas conversas não mexe na escolha", async () => {
  const set = await setup(<ProjectServices project={project("p1", "app")} />, { p1: { shown: ["s2"], create: true } });
  fireEvent.click(await screen.findByRole("switch", { name: "Deixar as conversas cadastrarem serviços" }));
  await waitFor(() => expect(set).toHaveBeenLastCalledWith("p1", { shown: ["s2"], create: false }));
});

test("os servidores da conversa seguem a escolha do projeto, com o projeto de fora à vista", async () => {
  await setup(<ChatServers projectId="p1" />, { p1: { shown: ["s2"], create: true } });
  await openServers();
  expect(await screen.findByText("Rest")).toBeTruthy();
  expect(screen.getByText("api")).toBeTruthy();
  expect(screen.queryByText("Web")).toBeNull();
});

test("a versão da tarefa aparece mesmo com os serviços do projeto fora da escolha", async () => {
  vi.spyOn(api, "taskServices").mockResolvedValue([{ ...service("s1", "p1", "Web"), task_id: "t1" }]);
  await setup(<ChatServers projectId="p1" taskId="t1" worktreeOpen />, { p1: { shown: ["s2"], create: true } });
  await openServers();
  const own = within(await screen.findByRole("list", { name: "Serviços na worktree da tarefa" }));
  expect(own.getByText("Web")).toBeTruthy();
  const list = within(screen.getByRole("list", { name: "Serviços do projeto" }));
  expect(list.getByText("Rest")).toBeTruthy();
  expect(list.queryByText("Web")).toBeNull();
});

test("a seção Servidores começa fechada e, sem escolha, traz só os serviços do projeto", async () => {
  await setup(<ChatServers projectId="p1" />);
  const title = await screen.findByRole("button", { name: /^Servidores.*0 de 1 ativos/ });
  expect(title.getAttribute("aria-expanded")).toBe("false");
  expect(screen.queryByRole("list")).toBeNull();
  fireEvent.click(title);
  expect(within(screen.getByRole("list", { name: "Serviços do projeto" })).getAllByRole("listitem")).toHaveLength(1);
  expect(screen.getByText("Web")).toBeTruthy();
  expect(screen.queryByText("Outros projetos")).toBeNull();
});

const outside = [
  { ...service("s2", "p2", "Rodando"), status: "ready" as const, pid: 1 },
  { ...service("s3", "p2", "Caiu daqui"), status: "exited" as const, exit_code: 1, started_by: "t1" },
  { ...service("s4", "p2", "Caiu de outra"), status: "exited" as const, exit_code: 1, started_by: "t2" },
  service("s5", "p2", "Parado"),
];

test("de outros projetos só aparecem os que rodam e os que caíram depois de a conversa os iniciar", async () => {
  await setup(<ChatServers projectId="p1" taskId="t1" />, {}, outside);
  await openServers();
  const others = within(await screen.findByRole("list", { name: "Outros projetos" }));
  expect(others.getAllByRole("listitem").map((item) => /Rodando|Caiu de outra|Caiu daqui|Parado/.exec(item.textContent ?? "")?.[0])).toEqual(["Rodando", "Caiu daqui"]);
  expect(others.getAllByText("api")).toHaveLength(2);
  // O total é o do projeto, que não tem serviços, e a saída para a janela continua à mão.
  expect(screen.getByText("0 de 0 ativos")).toBeTruthy();
  expect(screen.getByText(/Nenhum serviço à vista neste projeto/)).toBeTruthy();
  expect(screen.getByRole("button", { name: "Abrir Serviços" })).toBeTruthy();
});

test("com escolha gravada, o que ficou desmarcado não volta pelo grupo dos outros projetos", async () => {
  await setup(<ChatServers projectId="p1" taskId="t1" />, { p1: { shown: ["s5"], create: true } }, outside);
  await openServers();
  expect((await screen.findByRole("list", { name: "Serviços do projeto" })).textContent).toContain("Parado");
  expect(screen.queryByText("Rodando")).toBeNull();
  expect(screen.queryByText("Outros projetos")).toBeNull();
});

test("o serviço que o agent cadastrou aparece como cadastrado, sem pedir para salvar", async () => {
  const made = { name: "Rest", command: "x", cwd: "", env: {}, env_file: null, health_url: null, prepare: null };
  await setup(<ServiceProposal cwd="/app" proposal={{ service: made, existing: false, created: true, project: { id: "p2", name: "api" }, envKept: [], notes: null }} />);
  expect(await screen.findByText("O agent cadastrou o serviço Rest")).toBeTruthy();
  expect(await screen.findByRole("button", { name: "Abrir em Serviços" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Revisar/ })).toBeNull();
});

test("o cartão do cadastrado mostra a preparação, as variáveis e os arquivos, e não só o comando", async () => {
  const made = { name: "Rest", command: "pnpm dev", cwd: "", env: { NODE_OPTIONS: "--require ./x.js" }, env_file: ".env.local",
    health_url: "http://localhost:3000/ok", prepare: { command: "./gerar.sh", cwd: "web", every_start: true } };
  await setup(<ServiceProposal cwd="/app" proposal={{ service: made, existing: false, created: true, project: { id: "p2", name: "api" }, envKept: [], notes: null }} />);
  const card = await screen.findByRole("region", { name: "Rascunho do serviço Rest" });
  for (const text of ["pnpm dev", "./gerar.sh", "na pasta web", "NODE_OPTIONS=--require ./x.js", ".env.local", "http://localhost:3000/ok"]) {
    expect(card.textContent).toContain(text);
  }
});

test("a mudança proposta mostra só o nome das variáveis que ficam, e salvar não as apaga", async () => {
  await setup(null);
  vi.spyOn(api, "services").mockResolvedValue([{ ...service("s2", "p2", "Rest"), env: { SENHA: "hunter2", PORTA: "1" } }]);
  vi.spyOn(api, "system").mockResolvedValue({ shell: "/bin/bash", shell_kind: "posix" } as Awaited<ReturnType<typeof api.system>>);
  vi.spyOn(api, "serviceSuggestions").mockResolvedValue([]);
  vi.spyOn(api, "serviceProfiles").mockResolvedValue([]);
  const update = vi.spyOn(api, "updateService").mockRejectedValue(new Error("parou aqui"));
  const change = { name: "Rest", command: "novo", cwd: "", env: { PORTA: "2" } };
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <ServiceProposal cwd="/app" proposal={{ service: change, existing: true, created: false, project: { id: "p2", name: "api" }, envKept: ["SENHA"], notes: null }} />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Variáveis que ficam como estão: SENHA")).toBeTruthy();
  expect(document.body.textContent).not.toContain("hunter2");
  fireEvent.click(await screen.findByRole("button", { name: "Revisar a mudança" }));
  const dialog = within(await screen.findByRole("dialog"));
  fireEvent.click(dialog.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(update).toHaveBeenCalled());
  expect(update.mock.calls[0]![1].env).toEqual({ SENHA: "hunter2", PORTA: "2" });
});

test("o rascunho para outro projeto é salvo nele, e não no da conversa", async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "projects").mockResolvedValue([project("p1", "app"), project("p2", "api")]);
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "system").mockResolvedValue({ shell: "/bin/bash", shell_kind: "posix" } as Awaited<ReturnType<typeof api.system>>);
  vi.spyOn(api, "serviceSuggestions").mockResolvedValue([]);
  vi.spyOn(api, "serviceProfiles").mockResolvedValue([]);
  const create = vi.spyOn(api, "createService").mockRejectedValue(new Error("parou aqui"));
  const service = { name: "Web", command: "pnpm dev", cwd: "", env: {}, env_file: null, health_url: null, prepare: null };
  const show = (id: string) => (
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <ServiceProposal cwd="/app" proposal={{ service, existing: false, created: false, project: { id, name: "api" }, envKept: [], notes: null }} />
    </QueryClientProvider>
  );
  const view = render(show("p2"));
  expect(await screen.findByText("api")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Revisar e salvar" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Novo serviço" }));
  fireEvent.click(dialog.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(create).toHaveBeenCalled());
  expect(create.mock.calls[0]![0]).toBe("p2");
  view.unmount();

  // Um projeto que saiu do cadastro não cai no da conversa.
  render(show("p9"));
  expect(await screen.findByText("O projeto api não está mais cadastrado.")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Revisar e salvar" }).hasAttribute("disabled")).toBe(true);
});
