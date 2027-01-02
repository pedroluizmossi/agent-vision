import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, RouterProvider } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, ApiError, type InstalledPackage, type PackageItem, type PluginInfo, type StorePackage, type StoreView } from "@/api";
import { toast } from "@ui-sdk/react/toast";
import { THEME_VARS } from "@/lib/package-themes";
import { loadUserSettings } from "@/lib/user-settings";
import { createAppRouter } from "@/router";
import { check, openTab, resetSettingsTest, run, saved, setupDaemon } from "@/test/settings-app";

const both = (pt: string, en = pt) => ({ pt, en });
const colors = Object.fromEntries(Object.keys(THEME_VARS).map((key) => [key, ["oklch(0.9 0.01 240)", "oklch(0.2 0.02 250)"]])) as Record<string, [string, string]>;
const about = { version: "1.0.0", author: "agent-vision", license: "MIT" };
const snowItems: PackageItem[] = [{ id: "snow", name: both("Neve", "Snow"), type: "theme", colors }];
const axoItems: PackageItem[] = [{ id: "axolotl", name: both("Axolote", "Axolotl"), type: "mascot", path: "", spec: { art: "axo.png", size: [162, 162], frames: 2, moods: ["resting", "working"] } }];
const owlItems: PackageItem[] = [...snowItems, { id: "owl", name: both("Coruja de neve", "Snowy owl"), type: "icon", path: "", art: "owl.png", theme: "snow" }];
const listed = { size: 10_263, needs_app: null, installed: null, update: false, page: null };
const snow: StorePackage = { ...about, ...listed, id: "snow-theme", sha256: "s1", name: both("Neve", "Snow"), summary: both("Azul bem claro."), items: snowItems };
const axolotl: StorePackage = { ...about, ...listed, id: "axolotl-mascot", sha256: "a1", name: both("Axolote", "Axolotl"), summary: both("Um axolote de cachecol."), items: axoItems };
const owl: StorePackage = { ...about, ...listed, id: "owl-icon", sha256: "o1", name: both("Coruja de neve", "Snowy owl"), summary: both("Uma coruja branca."), items: owlItems };
const view = (packages: StorePackage[], extra: Partial<StoreView> = {}): StoreView => ({ state: "ready", packages, collections: [], featured: [], generated_at: "2026-12-30T12:00:00Z", checked_at: "2026-12-30T12:00:00Z", error: null, ...extra });
const asInstalled = ({ id, version, sha256, name, summary, author, license, items }: StorePackage): InstalledPackage =>
  ({ id, version, sha256, name, summary, author, license, items, installed_at: "2026-12-30T12:00:00Z" });

let here: InstalledPackage[];
let store: StoreView;

beforeEach(() => {
  setupDaemon();
  vi.stubGlobal("URL", Object.assign(URL, { createObjectURL: () => "blob:arte" }));
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  here = [];
  store = view([snow, axolotl]);
  vi.spyOn(api, "store").mockImplementation(async () => ({
    ...store, packages: store.packages.map((pkg) => ({ ...pkg, installed: here.find((other) => other.id === pkg.id)?.version ?? null })),
  }));
  vi.spyOn(api, "packages").mockImplementation(async () => here);
  vi.spyOn(api, "plugins").mockResolvedValue([]);
  const content = { version: "1.0.0", files: { "axo.png": { mime: "image/png", data: btoa("x") } } };
  vi.spyOn(api, "tryPackage").mockImplementation(async ({ id }) => ({ ...content, id, items: id === axolotl.id ? axoItems : snowItems }));
  vi.spyOn(api, "packageContent").mockImplementation(async (id) => ({ ...content, id, items: id === axolotl.id ? axoItems : snowItems }));
  vi.spyOn(api, "installPackage").mockImplementation(async ({ id }) => {
    const pkg = asInstalled(store.packages.find((other) => other.id === id)!);
    here = [...here.filter((other) => other.id !== id), pkg];
    return pkg;
  });
  vi.spyOn(api, "removePackage").mockImplementation(async (id) => { here = here.filter((other) => other.id !== id); });
});
afterEach(() => {
  resetSettingsTest();
  document.getElementById("av-package-themes")?.remove();
});

function open(path = "/store") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}
const card = (name: string) => screen.findByRole("listitem", { name });
const press = (within_: HTMLElement, name: string) => fireEvent.click(within(within_).getByRole("button", { name }));
const preset = () => document.documentElement.getAttribute("data-av-preset");
const rules = () => document.getElementById("av-package-themes")?.textContent ?? "";

test("experimentar um tema muda o app inteiro sem instalar nem gravar, e desfazer devolve o de antes", async () => {
  open();
  press(await card("Neve"), "Experimentar");
  const bar = await screen.findByRole("region", { name: "Prévia da loja" });
  expect(bar.textContent).toContain("Experimentando Neve. Nada foi instalado.");
  expect(preset()).toBe("pkg:snow-theme/snow");
  expect(rules()).toContain('data-av-preset="pkg:snow-theme/snow"');
  expect(saved().preset).toBeUndefined();
  expect(api.installPackage).not.toHaveBeenCalled();

  press(bar, "Desfazer");
  expect(screen.queryByRole("region", { name: "Prévia da loja" })).toBeNull();
  expect(preset()).toBe("carbon");
});

test("instalar um pacote de aparência direto do cartão guarda sem pôr em uso e oferece Usar", async () => {
  open();
  const item = await card("Neve");
  expect(within(item).getByRole("button", { name: "Experimentar" })).toBeTruthy();
  press(item, "Instalar");
  await waitFor(() => expect(api.installPackage).toHaveBeenCalledWith({ id: "snow-theme", sha256: "s1", language: "pt", replace: [] }));
  expect(preset()).toBe("carbon");
  expect(saved().preset).toBeUndefined();
  expect(await within(await card("Neve")).findByRole("button", { name: "Usar" })).toBeTruthy();
});

test("manter instala o que a pessoa viu, põe em uso e guarda as cores para a próxima abertura", async () => {
  open();
  press(await card("Neve"), "Experimentar");
  press(await screen.findByRole("region", { name: "Prévia da loja" }), "Manter");
  await waitFor(() => expect(screen.queryByRole("region", { name: "Prévia da loja" })).toBeNull());
  expect(api.installPackage).toHaveBeenCalledWith({ id: "snow-theme", sha256: "s1", language: "pt", replace: [] });
  expect(preset()).toBe("pkg:snow-theme/snow");
  expect(saved().preset).toBe("pkg:snow-theme/snow");
  await waitFor(() => expect(JSON.parse(localStorage.getItem("av.theme")!)).toMatchObject({ id: "pkg:snow-theme/snow", colors }));
  expect(within(await card("Neve")).getByText("Em uso")).toBeTruthy();
});

test("se a instalação falha, a prévia fica e diz por quê", async () => {
  vi.mocked(api.installPackage).mockRejectedValue(new ApiError("o pacote baixado não é o do catálogo", 502));
  open();
  press(await card("Neve"), "Experimentar");
  const bar = await screen.findByRole("region", { name: "Prévia da loja" });
  press(bar, "Manter");
  expect((await within(bar).findByRole("alert")).textContent).toContain("o pacote baixado não é o do catálogo");
  expect(saved().preset).toBeUndefined();
});

test("remover o que está em uso avisa antes e volta ao padrão", async () => {
  here = [asInstalled(snow)];
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", preset: "pkg:snow-theme/snow" }));
  open("/store?tab=installed");
  await waitFor(() => expect(preset()).toBe("pkg:snow-theme/snow"));
  press(await card("Neve"), "Remover");
  const dialog = await screen.findByRole("alertdialog", { name: "Remover Neve?" });
  expect(dialog.textContent).toContain("Ele está em uso: o app volta ao padrão no lugar dele.");
  press(dialog, "Remover");
  expect(await screen.findByText(/Nada instalado ainda/)).toBeTruthy();
  await waitFor(() => expect(preset()).toBe("carbon"));
  expect(saved().preset).toBe("carbon");
  expect(localStorage.getItem("av.theme")).toBeNull();
});

test("um tema instalado que a loja tirou do ar deixa de valer, com o motivo", async () => {
  here = [{ ...asInstalled(snow), revoked: { action: "disable", reason: both("cores ilegíveis") } }];
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", preset: "pkg:snow-theme/snow" }));
  open("/store?tab=installed");
  expect(await screen.findByText("A loja tirou do ar, e ele foi desligado aqui: cores ilegíveis")).toBeTruthy();
  expect(preset()).toBe("carbon");
  expect(within(await card("Neve")).queryByRole("button", { name: "Usar" })).toBeNull();
});

test("um tema retirado enquanto o app está aberto sai na consulta seguinte à loja", async () => {
  here = [asInstalled(snow)];
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", preset: "pkg:snow-theme/snow" }));
  open("/store?tab=installed");
  await card("Neve");
  await waitFor(() => expect(preset()).toBe("pkg:snow-theme/snow"));
  // O daemon passa a dizer que a versão foi retirada quando o catálogo novo chega.
  store = view([], { generated_at: "2026-12-31T12:00:00Z" });
  here = [{ ...asInstalled(snow), revoked: { action: "disable", reason: both("cores ilegíveis") } }];
  fireEvent.click(await screen.findByRole("button", { name: "Consultar a loja de novo" }));
  await waitFor(() => expect(preset()).toBe("carbon"));
});

test("o Mundo espera o visual da loja chegar, e mostra o do app se ele falhar", async () => {
  const spec = { sea: ["#101010", "#202020"], base: "island" };
  here = [{ ...asInstalled(snow), id: "space-skin", items: [{ id: "space", name: both("Espaço"), type: "skin", path: "", spec }] }];
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", liveSkin: "pkg:space-skin/space" }));
  localStorage.setItem("av.live.layout", JSON.stringify("world"));
  let fail: (error: Error) => void = () => {};
  vi.mocked(api.packageContent).mockReturnValue(new Promise((_, reject) => { fail = reject; }));
  open("/live");
  await waitFor(() => expect(api.packageContent).toHaveBeenCalledWith("space-skin"));
  await screen.findByRole("radio", { name: "Mundo" });
  await new Promise((resolve) => setTimeout(resolve, 300));
  expect(document.querySelector(".av-world-water")).toBeNull();
  fail(new Error("pasta apagada"));
  await waitFor(() => expect(document.querySelector(".av-world-water")).toBeTruthy());
});

const asks = { network: false, scopes: ["tasks:read"], max_autonomy: null, command: ["/usr/bin/node", "../main.ts"] };
const todo: StorePackage = {
  ...about, ...listed, id: "todo-plugin", sha256: "t1", name: both("My TODO"), summary: both("As suas pendências."),
  items: [{ id: "todo", name: both("My TODO"), type: "plugin", path: "plugin", asks, offers: { tools: true, events: false, screens: ["Meus TODOs"], places: ["chat_banner", "lugar_de_amanha"], icon: "list_checks" }, needs: both("Node.js 22.18 ou mais novo") }],
};
const plugin = (status: PluginInfo["status"]): PluginInfo => ({
  id: "todo", status, enabled: status !== "disabled", dir: "/plugins/todo", has_settings: false, embedded: false, digest: "sha256:abc", content_changed: false, changes: [], actions: [], runtime: "not_started",
  manifest: { id: "todo", name: "My TODO", version: "1.0.0", api: 1, command: asks.command, contributes: { tools: true, events: false }, permissions: { network: false, scopes: asks.scopes } },
} as unknown as PluginInfo);

test("um plugin mostra o que pede antes de baixar, e a aprovação abre logo depois de instalar", async () => {
  store = view([todo]);
  open();
  const item = await card("My TODO");
  // O lugar que esta versão do app não conhece fica de fora.
  expect(item.textContent).toContain("Aparece em: Tela própria, Faixa no topo da conversa");
  expect(item.textContent).not.toContain("lugar_de_amanha");
  expect(within(item).queryByRole("button", { name: "Experimentar" })).toBeNull();
  press(item, "Ver My TODO de perto");
  const wants = within(await screen.findByRole("region", { name: "O que ele pede" }));
  for (const text of ["Node.js 22.18 ou mais novo", "Desligada", "/usr/bin/node ../main.ts"]) expect(wants.getByText(text)).toBeTruthy();
  expect(wants.getByText(/ferramentas que os agents podem chamar/)).toBeTruthy();
  expect(api.tryPackage).not.toHaveBeenCalled();

  vi.mocked(api.plugins).mockResolvedValue([plugin("disabled")]);
  fireEvent.click(screen.getByRole("button", { name: "Instalar" }));
  expect(await screen.findByRole("dialog", { name: /Ligar .*My TODO|My TODO.*\?/ })).toBeTruthy();
  expect(api.installPackage).toHaveBeenCalledWith({ id: "todo-plugin", sha256: "t1", language: "pt", replace: [] });
});

test("um plugin instalado liga e desliga pela loja, e removê-lo avisa que os dados vão junto", async () => {
  here = [asInstalled(todo)];
  store = view([todo]);
  vi.mocked(api.plugins).mockResolvedValue([plugin("enabled")]);
  open("/store?tab=installed");
  const item = await card("My TODO");
  await within(item).findByRole("button", { name: "Desligar" });
  expect(within(item).getByText("Ligado")).toBeTruthy();
  expect(within(item).queryByRole("button", { name: "Usar" })).toBeNull();
  press(item, "Remover");
  expect((await screen.findByRole("alertdialog", { name: "Remover My TODO?" })).textContent).toContain("Os dados que ele guardou também são apagados.");
});

test("a atualização automática não vale para plugin, e uma que pede algo novo abre a aprovação", async () => {
  here = [asInstalled(todo)];
  store = view([{ ...todo, version: "1.1.0", sha256: "t2", update: true }]);
  vi.mocked(api.plugins).mockResolvedValue([plugin("needs_approval")]);
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", storeAutoUpdate: true }));
  open("/store?tab=installed");
  const item = await card("My TODO");
  await screen.findByText("1 pacote tem versão nova.");
  expect(api.installPackage).not.toHaveBeenCalled();
  press(item, "Atualizar");
  press(await screen.findByRole("dialog", { name: "Atualizar My TODO para a 1.1.0?" }), "Atualizar");
  await waitFor(() => expect(api.installPackage).toHaveBeenCalledWith({ id: "todo-plugin", sha256: "t2", language: "pt", replace: [] }));
  expect(await screen.findByRole("dialog", { name: /My TODO/ })).toBeTruthy();
});

test("o plugin mexido à mão diz por que a loja não o atualiza", async () => {
  here = [{ ...asInstalled(todo), modified: true }];
  store = view([todo]);
  vi.mocked(api.plugins).mockResolvedValue([plugin("disabled")]);
  open("/store?type=plugin");
  expect((await card("My TODO")).textContent).toContain("Os arquivos deste plugin foram mudados neste computador, então a loja não o atualiza.");
});

test("o filtro e a busca acham por tipo e por palavra", async () => {
  store = view([snow, axolotl, todo]);
  const router = open();
  await card("Neve");
  fireEvent.click(screen.getByRole("radio", { name: "Aparência" }));
  await waitFor(() => expect(screen.queryByRole("listitem", { name: "My TODO" })).toBeNull());
  expect(router.state.location.search).toMatchObject({ type: "look" });
  expect(await card("Axolote")).toBeTruthy();
  fireEvent.click(screen.getByRole("radio", { name: "Tudo" }));
  await card("Neve");
  fireEvent.change(screen.getByRole("searchbox", { name: "Buscar na loja" }), { target: { value: "PENDENCIAS" } });
  await waitFor(() => expect(screen.queryByRole("listitem", { name: "Neve" })).toBeNull());
  expect(await card("My TODO")).toBeTruthy();
});

test.each([
  ["ainda não publicada", { state: "unpublished", packages: [] }, /A loja ainda não abriu/],
  ["desligada", { state: "off", packages: [] }, /A loja está desligada neste computador/],
  ["sem internet", { error: "sem conexão" }, /A loja não respondeu. Este é o catálogo de/],
  ["sem internet nem catálogo guardado", { error: "sem conexão", generated_at: null, packages: [] }, /A loja não respondeu: sem conexão/],
] as const)("com a loja %s, a tela diz o que houve", async (_, extra, text) => {
  store = view([snow], extra as Partial<StoreView>);
  open();
  expect(await screen.findByText(text)).toBeTruthy();
});

test("um pacote que pede um app mais novo mostra a versão no lugar dos botões", async () => {
  store = view([{ ...axolotl, needs_app: "0.99.0" }]);
  open();
  const item = await card("Axolote");
  expect(item.textContent).toContain("Pede o agent-vision 0.99.0 ou mais novo.");
  expect(within(item).queryByRole("button", { name: "Instalar" })).toBeNull();
  expect(api.tryPackage).not.toHaveBeenCalled();
});

test("um mascote instalado aparece nas Configurações ao lado dos do app e pode ser o companheiro", async () => {
  here = [asInstalled(axolotl)];
  open("/store?tab=installed");
  press(await card("Axolote"), "Usar");
  expect(saved().companion).toBe("pkg:axolotl-mascot/axolotl");
  expect(within(await card("Axolote")).getByText("Em uso")).toBeTruthy();
});

test("o ícone da loja vai ao cabeçalho, à aba e à janela, e o tema dele é só oferecido", async () => {
  const invoke = vi.fn(async (_command: string, _args?: unknown): Promise<unknown> => undefined);
  const favicon = document.head.appendChild(Object.assign(document.createElement("link"), { rel: "icon", href: "/app-icon.svg" }));
  const context = { fillRect: () => {}, drawImage: () => {}, getImageData: () => ({ data: new Uint8ClampedArray(8) }) };
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(context as never);
  Object.assign(HTMLImageElement.prototype, { decode: async () => {} });
  Object.assign(window, { __TAURI__: { core: { invoke } } });
  vi.mocked(api.packageContent).mockResolvedValue({ id: owl.id, version: "1.0.0", items: owlItems, files: { "owl.png": { mime: "image/png", data: btoa("x") } } });
  here = [asInstalled(owl)];
  try {
    open("/");
    const brand = () => document.querySelector("header img");
    await waitFor(() => expect(brand()?.getAttribute("src")).toBe("/app-icon.svg"));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("set_app_icon", { pixels: null }));
    fireEvent.click(screen.getByRole("button", { name: "Configurações" }));
    openTab("Aparência");
    const choices = within(await screen.findByRole("radiogroup", { name: "Ícone do app" }));
    fireEvent.click(choices.getByRole("radio", { name: "Coruja de neve" }));
    await waitFor(() => expect(brand()?.getAttribute("src")).toBe("blob:arte"));
    expect(favicon.getAttribute("href")).toBe("blob:arte");
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("set_app_icon", { pixels: btoa("\0".repeat(8)) }));
    expect(saved().appIcon).toBe("pkg:owl-icon/owl");
    expect(loadUserSettings().preset).toBe("carbon");
    fireEvent.click(screen.getByRole("button", { name: "Usar também o tema Neve" }));
    await waitFor(() => expect(saved().preset).toBe("pkg:owl-icon/snow"));
    expect(screen.queryByRole("button", { name: "Usar também o tema Neve" })).toBeNull();
  } finally {
    favicon.remove();
    Reflect.deleteProperty(HTMLImageElement.prototype, "decode");
    Reflect.deleteProperty(window, "__TAURI__");
  }
});

test("quem usava um mascote que foi para a loja o recebe de volta, e removê-lo não o traz outra vez", async () => {
  const items: PackageItem[] = [{ ...axoItems[0]!, id: "cat", name: both("Gato", "Cat") } as PackageItem];
  store = view([{ ...axolotl, id: "cat-mascot", sha256: "c1", name: both("Gato", "Cat"), items }, { ...axolotl, id: "fox-mascot", sha256: "f1" }]);
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", companion: "cat" }));
  open("/store?tab=installed");
  await waitFor(() => expect(api.installPackage).toHaveBeenCalledWith({ id: "cat-mascot", sha256: "c1", language: "pt", replace: [] }));
  expect(api.installPackage).toHaveBeenCalledTimes(1);
  expect(within(await card("Gato")).getByText("Em uso")).toBeTruthy();
  press(await card("Gato"), "Remover");
  press(await screen.findByRole("alertdialog", { name: "Remover Gato?" }), "Remover");
  await waitFor(() => expect(saved().companion).toBe("off"));
  expect(api.installPackage).toHaveBeenCalledTimes(1);
});

test("remover um mascote que foi para a loja, já instalado de antes, não o instala outra vez", async () => {
  const items: PackageItem[] = [{ ...axoItems[0]!, id: "cat", name: both("Gato", "Cat") } as PackageItem];
  const cat = { ...axolotl, id: "cat-mascot", sha256: "c1", name: both("Gato", "Cat"), items };
  store = view([cat]);
  here = [asInstalled(cat)];
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", companion: "cat" }));
  // A loja responde depois da lista dos instalados.
  const fast = vi.mocked(api.store).getMockImplementation()!;
  vi.mocked(api.store).mockImplementation(async (...args) => {
    await new Promise((done) => setTimeout(done, 100));
    return fast(...args);
  });
  open("/store?tab=installed");
  press(await card("Gato"), "Remover");
  press(await screen.findByRole("alertdialog", { name: "Remover Gato?" }), "Remover");
  await waitFor(() => expect(saved().companion).toBe("off"));
  await new Promise((done) => setTimeout(done, 300));
  expect(api.installPackage).not.toHaveBeenCalled();
});

test("com a opção ligada, a versão nova entra sozinha; sem ela, a loja só avisa", async () => {
  here = [asInstalled(snow)];
  store = view([{ ...snow, version: "1.1.0", sha256: "s2", update: true }]);
  open("/store?tab=installed");
  expect(await screen.findByText("1 pacote tem versão nova.")).toBeTruthy();
  expect(screen.getByText("1 atualização na loja")).toBeTruthy();
  expect(api.installPackage).not.toHaveBeenCalled();
  press(await card("Neve"), "Atualizar");
  await waitFor(() => expect(api.installPackage).toHaveBeenCalledWith({ id: "snow-theme", sha256: "s2", language: "pt", replace: [] }));
});

test("a atualização automática instala cada versão uma vez, mesmo quando falha", async () => {
  here = [asInstalled(snow)];
  store = view([{ ...snow, version: "1.1.0", sha256: "s2", update: true }]);
  vi.mocked(api.installPackage).mockRejectedValue(new Error("sem espaço"));
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", storeAutoUpdate: true }));
  open("/store");
  await waitFor(() => expect(api.installPackage).toHaveBeenCalledWith({ id: "snow-theme", sha256: "s2", language: "pt", replace: [] }));
  fireEvent.click(await screen.findByRole("button", { name: "Consultar a loja de novo" }));
  await waitFor(() => expect(api.store).toHaveBeenCalledWith(true));
  await card("Neve");
  expect(api.installPackage).toHaveBeenCalledTimes(1);
});

test("as opções da loja ficam em Extensões, e o tema leva da escolha até ela", async () => {
  here = [asInstalled(snow)];
  const router = open("/usage");
  await screen.findAllByRole("link", { name: "Loja" });
  await run({ ref: "Configurações", action: "press" });
  await screen.findByRole("dialog", { name: "Configurações" });
  openTab("Extensões");
  fireEvent.click(await screen.findByRole("button", { name: "Loja" }));
  await check("Procurar versões novas", false);
  await check("Atualizar sozinho", true);
  expect(saved()).toMatchObject({ storeCheck: false, storeAutoUpdate: true });

  openTab("Aparência");
  fireEvent.click(await screen.findByRole("radio", { name: "Neve" }));
  await waitFor(() => expect(preset()).toBe("pkg:snow-theme/snow"));
  fireEvent.click(screen.getByRole("link", { name: "Mais temas na loja" }));
  await waitFor(() => expect(router.state.location).toMatchObject({ pathname: "/store", search: { type: "look" } }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Configurações" })).toBeNull());
});

test("sem nada instalado, o app não consulta a loja por conta própria", async () => {
  open("/usage");
  await waitFor(() => expect(api.packages).toHaveBeenCalled());
  await screen.findAllByRole("link", { name: "Loja" });
  expect(api.store).not.toHaveBeenCalled();
});

test("a busca aceita as palavras fora de ordem e o tipo, e Recarregar diz quando não deu", async () => {
  open();
  await card("Neve");
  const search = screen.getByRole("searchbox", { name: "Buscar na loja" });
  fireEvent.change(search, { target: { value: "claro tema" } });
  await waitFor(() => expect(screen.queryByRole("listitem", { name: "Axolote" })).toBeNull());
  expect(await card("Neve")).toBeTruthy();
  vi.mocked(api.store).mockRejectedValue(new Error("daemon parado"));
  const warn = vi.spyOn(toast, "error");
  fireEvent.click(screen.getByRole("button", { name: "Consultar a loja de novo" }));
  await waitFor(() => expect(warn).toHaveBeenCalledWith("A loja não respondeu: daemon parado"));
  expect(await card("Neve")).toBeTruthy();
});

test("o plugin instalado cuja aprovação não dá para ler não vira uma falha de instalação", async () => {
  const ok = vi.spyOn(toast, "success");
  const bad = vi.spyOn(toast, "error");
  store = view([todo]);
  open();
  const item = await card("My TODO");
  vi.mocked(api.plugins).mockRejectedValue(new Error("fora do ar"));
  press(item, "Instalar");
  await waitFor(() => expect(ok).toHaveBeenCalledWith("My TODO está instalado", { description: "Não deu para conferir se ele está ligado. Veja em Instalados." }));
  expect(bad).not.toHaveBeenCalled();
});
