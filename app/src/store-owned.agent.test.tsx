import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, RouterProvider } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { toast } from "@ui-sdk/react/toast";
import { api, type Connection, type InstalledPackage, type PackageItem, type PlannedItem, type StorePackage } from "@/api";
import { createAppRouter } from "@/router";
import { resetSettingsTest, setupDaemon } from "@/test/settings-app";

const both = (pt: string, en = pt) => ({ pt, en });
const about = { version: "1.0.0", author: "agent-vision", license: "MIT", size: 9_000, needs_app: null, installed: null, update: false, page: null };
const server: PackageItem = {
  id: "um", name: both("Um"), type: "connection",
  server: { transport: { kind: "stdio", command: ["npx", "-y", "um@1.0.0"] }, credential: { var: "UM_KEY", target: { to: "env", var: "UM_KEY" }, optional: false, help: both("Crie em um.com/chaves.") } },
};
const guide: PackageItem[] = [
  { id: "adr", name: both("Escrever ADR"), type: "skill", path: "adr", files: ["SKILL.md", "refs/modelo.md"] },
  { id: "autor", name: both("Autor"), type: "preset", preset: { description: both("Escreve decisões"), instructions: "Escreva.", autonomy: "full", isolated: false, skills: ["adr"] } },
];
const mcp: StorePackage = { ...about, id: "um-mcp", sha256: "m1", name: both("Um MCP"), summary: both("Um servidor."), items: [server] };
const kit: StorePackage = { ...about, id: "adr-kit", sha256: "k1", name: both("Decisões"), summary: both("Escreve ADRs."), items: guide };
const planned = (id: string, extra: Partial<PlannedItem> = {}): PlannedItem => ({ id, target: id, change: "create", mine: null, files: [], twin: null, ...extra });
const connection: Connection = {
  name: "um", description: "", transport: { kind: "stdio", command: ["npx", "-y", "um@1.0.0"] }, everywhere: false, terminal: false, enabled: false,
  note: "Falta a chave", package: "um-mcp/um", created_at: "2026-12-31T00:00:00Z", updated_at: "2026-12-31T00:00:00Z",
};

let store: StorePackage[];
let here: InstalledPackage[];
let plan: PlannedItem[];

beforeEach(() => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  store = [mcp, kit];
  here = [];
  vi.spyOn(api, "store").mockImplementation(async () => ({ state: "ready", packages: store, collections: [], featured: [], generated_at: "2026-12-31T00:00:00Z", checked_at: null, error: null }));
  vi.spyOn(api, "packages").mockImplementation(async () => here);
  vi.spyOn(api, "plugins").mockResolvedValue([]);
  vi.spyOn(api, "connections").mockImplementation(async () => (here.some((pkg) => pkg.id === "um-mcp") ? [connection] : []));
  vi.spyOn(api, "planPackage").mockImplementation(async ({ id }) => ({ id, version: "1.0.0", items: plan }));
  vi.spyOn(api, "installPackage").mockImplementation(async ({ id }) => {
    const pkg = store.find((other) => other.id === id)!;
    const record: InstalledPackage = { ...pkg, installed_at: "2026-12-31T00:00:00Z", placed: plan.map((one) => ({ item: one.id, target: one.target, hash: "h" })) };
    here = [record];
    store = store.map((other) => (other.id === id ? { ...other, installed: other.version, update: false } : other));
    return record;
  });
  vi.spyOn(toast, "success");
  vi.spyOn(api, "updateSkill").mockResolvedValue({ name: "adr", description: "", everywhere: true, terminal: false });
});
afterEach(() => resetSettingsTest());

function open(path = "/store") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [path] }))} /></QueryClientProvider>);
}
const card = (name: string) => screen.findByRole("listitem", { name });
const press = (inside: HTMLElement, name: string) => fireEvent.click(within(inside).getByRole("button", { name }));

test("o servidor MCP mostra o comando e a chave, entra desligado e abre a conexão para a pessoa ligar", async () => {
  plan = [planned("um", { files: [{ path: "", before: null, after: "npx -y um@1.0.0" }] })];
  open();
  const found = await card("Um MCP");
  expect(within(found).queryByRole("button", { name: "Experimentar" })).toBeNull();
  press(found, "Instalar");
  const review = await screen.findByRole("dialog", { name: "Instalar Um MCP?" });
  expect(await within(review).findByText("npx -y um@1.0.0")).toBeTruthy();
  expect(within(review).getByText("Pede UM_KEY")).toBeTruthy();
  expect(within(review).getByText("Crie em um.com/chaves.")).toBeTruthy();
  expect(api.installPackage).not.toHaveBeenCalled();
  press(review, "Instalar");
  expect(await screen.findByRole("dialog", { name: /um/ })).toBeTruthy();
  await screen.findByRole("note");
  expect(api.installPackage).toHaveBeenCalledWith({ id: "um-mcp", sha256: "m1", language: "pt", replace: [] });
  expect(within(await card("Um MCP")).getByText("Desligado")).toBeTruthy();
  expect(within(await card("Um MCP")).getByText("Instalado")).toBeTruthy();
});

test("a skill mostra o texto inteiro e só vale onde a pessoa marcar", async () => {
  plan = [
    planned("adr", { target: "adr-2", files: [{ path: "SKILL.md", before: null, after: "Escreva a decisão" }, { path: "refs/modelo.md", before: null, after: "# Modelo" }] }),
    planned("autor", { target: "Autor", files: [{ path: "", before: null, after: "Escreva." }] }),
  ];
  open();
  press(await card("Decisões"), "Instalar");
  const review = await screen.findByRole("dialog", { name: "Instalar Decisões?" });
  const skill = await within(review).findByRole("region", { name: "adr-2" });
  expect(within(skill).getByText("Escreva a decisão")).toBeTruthy();
  expect(within(skill).getByText("Você já tem adr, então este entra como adr-2.")).toBeTruthy();
  fireEvent.click(within(skill).getByRole("button", { name: "refs/modelo.md" }));
  expect(await within(skill).findByText("# Modelo")).toBeTruthy();
  expect(within(within(review).getByRole("region", { name: "Autor" })).getByText(/Tem acesso total/)).toBeTruthy();
  const [everywhere, terminal] = within(skill).getAllByRole("switch");
  expect([everywhere, terminal].map((one) => one!.getAttribute("aria-checked"))).toEqual(["false", "false"]);
  fireEvent.click(everywhere!);
  press(review, "Instalar");
  await waitFor(() => expect(api.updateSkill).toHaveBeenCalledWith("adr-2", expect.objectContaining({ everywhere: true, terminal: false })));
  await waitFor(() => expect(toast.success).toHaveBeenCalledWith("Decisões está instalado", { action: { label: "Abrir o preset", onAction: expect.any(Function) } }));
});

test("a atualização mostra o que muda, e o que a pessoa editou só troca se ela pedir", async () => {
  here = [{ ...kit, installed_at: "2026-12-31T00:00:00Z", placed: [], edited: ["adr"] }];
  store = [{ ...kit, version: "1.1.0", sha256: "k2", installed: "1.0.0", update: true }];
  plan = [
    planned("adr", { change: "update", mine: "edited", files: [{ path: "SKILL.md", before: "Um\nMeu", after: "Um\nDois" }] }),
    planned("autor", { target: "Autor", change: "same", files: [{ path: "", before: "Escreva.", after: "Escreva." }] }),
  ];
  open("/store?tab=installed");
  const found = await card("Decisões");
  expect(within(found).getByText(/Você mudou o texto/)).toBeTruthy();
  press(found, "Atualizar");
  const review = await screen.findByRole("dialog", { name: "Atualizar Decisões?" });
  const skill = await within(review).findByRole("region", { name: "adr" });
  expect(within(skill).getByText("-Meu")).toBeTruthy();
  expect(within(skill).getByText("+Dois")).toBeTruthy();
  expect(within(skill).queryByRole("switch")).toBeNull();
  expect(within(review).getByText("A loja não mudou nada aqui.")).toBeTruthy();
  fireEvent.click(within(skill).getByRole("checkbox", { name: /Trocar pelo da loja/ }));
  press(review, "Atualizar");
  await waitFor(() => expect(api.installPackage).toHaveBeenCalledWith({ id: "adr-kit", sha256: "k2", language: "pt", replace: ["adr"] }));
  await waitFor(() => expect(toast.success).toHaveBeenCalledWith("Decisões está em dia"));
});

test("a recusa do daemon aparece na leitura, e nada é instalado", async () => {
  vi.mocked(api.planPackage).mockRejectedValue(new Error("o pacote recebido não é o do catálogo"));
  open();
  press(await card("Um MCP"), "Instalar");
  const review = await screen.findByRole("dialog", { name: "Instalar Um MCP?" });
  expect((await within(review).findByRole("alert")).textContent).toContain("não é o do catálogo");
  expect(within(review).getByRole("button", { name: "Instalar" })).toHaveProperty("disabled", true);
});

test("o filtro só tem os tipos que a loja traz", async () => {
  open();
  await card("Um MCP");
  const filter = screen.getByRole("radiogroup", { name: "O que mostrar" });
  expect(within(filter).getAllByRole("radio").map((one) => one.textContent)).toEqual(["Tudo", "Servidores MCP", "Skills e presets"]);
  fireEvent.click(within(filter).getByRole("radio", { name: "Skills e presets" }));
  await waitFor(() => expect(screen.queryByRole("listitem", { name: "Um MCP" })).toBeNull());
  expect(await card("Decisões")).toBeTruthy();
});

test("o servidor instalado cuja conexão não dá para ler avisa onde ligar", async () => {
  plan = [planned("um", { files: [{ path: "", before: null, after: "npx -y um@1.0.0" }] })];
  open();
  press(await card("Um MCP"), "Instalar");
  const review = await screen.findByRole("dialog", { name: "Instalar Um MCP?" });
  await within(review).findByText("npx -y um@1.0.0");
  vi.mocked(api.connections).mockRejectedValue(new Error("fora do ar"));
  press(review, "Instalar");
  await waitFor(() => expect(toast.success).toHaveBeenCalledWith("Um MCP está instalado", { description: expect.stringContaining("Configurações → Conexões") }));
});
