import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Project, type Service } from "@/api";
import i18n from "@/lib/i18n";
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

async function setup(view: React.ReactNode, prefs: Awaited<ReturnType<typeof api.servicePrefs>> = {}) {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "projects").mockResolvedValue([project("p1", "app"), project("p2", "api")]);
  vi.spyOn(api, "services").mockResolvedValue([service("s2", "p2", "Rest"), service("s1", "p1", "Web")]);
  vi.spyOn(api, "servicePrefs").mockResolvedValue(prefs);
  const set = vi.spyOn(api, "setServicePrefs").mockImplementation(async (id, next) => ({ [id]: next }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}>{view}</QueryClientProvider>);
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
  expect(await screen.findByText("Rest")).toBeTruthy();
  expect(screen.getByText("api")).toBeTruthy();
  expect(screen.queryByText("Web")).toBeNull();
});

test("a versão da tarefa aparece mesmo com os serviços do projeto fora da escolha", async () => {
  vi.spyOn(api, "taskServices").mockResolvedValue([{ ...service("s1", "p1", "Web"), task_id: "t1" }]);
  await setup(<ChatServers projectId="p1" taskId="t1" worktreeOpen />, { p1: { shown: ["s2"], create: true } });
  const own = within(await screen.findByRole("list", { name: "Serviços na worktree da tarefa" }));
  expect(own.getByText("Web")).toBeTruthy();
  const list = within(screen.getByRole("list", { name: "Serviços do projeto" }));
  expect(list.getByText("Rest")).toBeTruthy();
  expect(list.queryByText("Web")).toBeNull();
});

test("sem escolha, a conversa mostra os serviços de todos os projetos, os dela primeiro", async () => {
  await setup(<ChatServers projectId="p1" />);
  const list = within(await screen.findByRole("list"));
  expect(list.getAllByRole("listitem").map((item) => /Web|Rest/.exec(item.textContent ?? "")?.[0])).toEqual(["Web", "Rest"]);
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
