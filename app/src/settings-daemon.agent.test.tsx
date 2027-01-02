import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";

// Este arquivo exercita o acesso de verdade, não o de daemon parado, padrão dos testes.
vi.unmock("@/lib/app-settings");
import { toast } from "@ui-sdk/react/toast";
import { ApiError, api, type AppSettings, type PluginInfo } from "@/api";
import { openTab, renderApp, resetSettingsTest, setupDaemon } from "@/test/settings-app";
import { appSettingsChanged } from "@/lib/app-settings";
import { loadUserSettings } from "@/lib/user-settings";
import { SETTINGS_PENDING_PREFIX } from "@/lib/settings-pending";
import { SETTINGS_BEFORE_FILE_KEY, SETTINGS_PREFS_MIGRATED_KEY } from "@/lib/settings-migration";
import { defaultLayout, placesOf, toolWindows } from "@/lib/tool-windows";

/** O daemon de verdade para as preferências; o resto da API é o de `setupDaemon`. `bus` é o WebSocket dele. */
function setupSettings(initial?: Record<string, unknown>) {
  const clone = <T,>(value: T): T => JSON.parse(JSON.stringify(value)) as T;
  let settings = clone(initial ?? {});
  let seq = initial ? 1 : 0;
  let failure: Error | null = null;
  let readFailure: Error | null = null;
  const merges: Record<string, unknown>[] = [];
  const state = (saved: boolean): AppSettings => ({ saved, settings: clone(settings), version: seq ? `v${seq}` : null, wallpaper: null });
  const sockets: { onmessage?: (event: { data: string }) => void }[] = [];
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    constructor() { sockets.push(this); queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  const read = vi.spyOn(api, "appSettings").mockImplementation(async () => {
    if (readFailure) throw readFailure;
    return state(seq > 0);
  });
  vi.spyOn(api, "saveAppSettings").mockImplementation(async (set, onlyIfUnset) => {
    if (failure) throw failure;
    const saved = seq > 0;
    if (!onlyIfUnset) merges.push(clone(set));
    const next = onlyIfUnset ? { ...clone(set), ...settings } : { ...settings, ...clone(set) };
    if (JSON.stringify(next) !== JSON.stringify(settings)) { settings = next; seq++; }
    return state(saved);
  });
  vi.spyOn(api, "appWallpaper").mockResolvedValue({ version: null, type: null, data: null });
  return {
    merges,
    read,
    get settings() { return settings; },
    fail(error: Error) { failure = readFailure = error; },
    /** Ainda lê, como com o disco cheio. */
    failToSave(error: Error) { failure = error; },
    recover() { failure = readFailure = null; },
    /** Outra janela mudou, e o daemon avisa esta. */
    async changeElsewhere(next: Record<string, unknown>) {
      settings = clone(next);
      seq++;
      await act(async () => { for (const socket of sockets) socket.onmessage?.({ data: JSON.stringify({ kind: "app_settings_changed" }) }); });
    },
  };
}

const offline = new Error("sem resposta do daemon");
const disk = new ApiError("disco cheio", 500, "internal");
const pendingKeys = () => Object.keys(localStorage).filter((key) => key.startsWith(SETTINGS_PENDING_PREFIX));

afterEach(resetSettingsTest);

test("sem av.settings local, o app monta com o que o daemon tem", async () => {
  setupDaemon();
  localStorage.removeItem("av.settings");
  setupSettings({ theme: "dark", language: "pt-BR", accent: "pink" });
  renderApp();
  await waitFor(() => expect(document.documentElement.getAttribute("data-av-theme")).toBe("dark"));
  expect(document.documentElement.getAttribute("data-av-accent")).toBe("pink");
  expect(await screen.findByRole("button", { name: "Configurações" })).toBeTruthy();
  expect(document.documentElement.lang).toBe("pt-BR");
  expect(JSON.parse(localStorage.getItem("av.settings")!)).toMatchObject({ theme: "dark", language: "pt-BR", accent: "pink" });
});

test("uma mudança em outra janela atualiza tema e idioma na tela sem recarregar", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", theme: "light" }));
  const daemon = setupSettings({ language: "pt-BR", theme: "light" });
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  await waitFor(() => expect(localStorage.getItem(SETTINGS_PREFS_MIGRATED_KEY)).toBe("true"));
  expect(document.documentElement.getAttribute("data-av-theme")).toBe("light");

  await daemon.changeElsewhere({ language: "en", theme: "dark" });
  await waitFor(() => expect(document.documentElement.getAttribute("data-av-theme")).toBe("dark"));
  expect(await screen.findByRole("button", { name: "Settings" })).toBeTruthy();
  expect(document.documentElement.lang).toBe("en");
});

test("com o daemon parado, muda na hora sem aviso e chega a ele na volta", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", theme: "light" }));
  const daemon = setupSettings({ language: "pt-BR", theme: "light" });
  daemon.fail(offline);
  const failed = vi.spyOn(toast, "error");
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  openTab("Aparência");
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Modo" })).getByRole("radio", { name: "Escuro" }));
  await waitFor(() => expect(document.documentElement.getAttribute("data-av-theme")).toBe("dark"));
  expect(pendingKeys()).toHaveLength(1);
  expect(failed).not.toHaveBeenCalled();

  daemon.recover();
  act(() => appSettingsChanged());
  await waitFor(() => expect(daemon.settings.theme).toBe("dark"));
  await waitFor(() => expect(pendingKeys()).toEqual([]));
});

test("falha ao salvar avisa uma vez em português e a mudança não se perde ao recarregar", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const daemon = setupSettings({ language: "pt-BR", theme: "system" });
  const failed = vi.spyOn(toast, "error");
  const app = renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  openTab("Aparência");
  daemon.failToSave(disk);
  failed.mockClear();
  const theme = within(dialog.getByRole("radiogroup", { name: "Modo" }));
  fireEvent.click(theme.getByRole("radio", { name: "Escuro" }));
  await waitFor(() => expect(failed).toHaveBeenCalledTimes(1));
  expect(failed.mock.calls[0]![0]).toBe("Não foi possível salvar as preferências");
  expect(document.documentElement.getAttribute("data-av-theme")).toBe("dark");
  expect(pendingKeys()).toHaveLength(1);

  // Recarrega: o pendente continua guardado e é gravado quando o daemon volta a gravar.
  app.unmount();
  daemon.recover();
  renderApp();
  expect(await screen.findByRole("button", { name: "Configurações" })).toBeTruthy();
  await waitFor(() => expect(daemon.settings.theme).toBe("dark"));
  await waitFor(() => expect(loadUserSettings().theme).toBe("dark"));
  expect(pendingKeys()).toEqual([]);
});

test("falha ao ler avisa sem falar em salvar", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const daemon = setupSettings({ language: "pt-BR" });
  daemon.fail(disk);
  const failed = vi.spyOn(toast, "error");
  renderApp();
  await waitFor(() => expect(failed).toHaveBeenCalledTimes(1));
  expect(failed.mock.calls[0]![0]).toBe("Não foi possível ler as preferências");
  expect(failed.mock.calls[0]![1]).toMatchObject({ description: "O app segue com a cópia desta janela e tenta de novo em instantes." });
});

test("falha ao ler avisa em inglês", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "en" }));
  const daemon = setupSettings({ language: "en" });
  daemon.fail(disk);
  const failed = vi.spyOn(toast, "error");
  renderApp();
  await waitFor(() => expect(failed).toHaveBeenCalledTimes(1));
  expect(failed.mock.calls[0]![0]).toBe("Could not read your preferences");
});

test("campo recusado avisa que não será tentado de novo", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const daemon = setupSettings({ language: "pt-BR", theme: "system" });
  const failed = vi.spyOn(toast, "error");
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  openTab("Aparência");
  daemon.failToSave(new ApiError("recusado", 400, "invalid"));
  failed.mockClear();
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Modo" })).getByRole("radio", { name: "Escuro" }));
  await waitFor(() => expect(failed).toHaveBeenCalledTimes(1));
  expect(failed.mock.calls[0]![0]).toBe("Esta mudança não foi salva");
  expect(failed.mock.calls[0]![1]).toMatchObject({ description: "O valor escolhido não foi aceito e não será tentado de novo. Escolha outro ou restaure o padrão." });
});

test("falha ao salvar avisa em inglês", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "en" }));
  const daemon = setupSettings({ language: "en", theme: "system" });
  const failed = vi.spyOn(toast, "error");
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Appearance" }));
  daemon.failToSave(disk);
  failed.mockClear();
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Mode" })).getByRole("radio", { name: "Dark" }));
  await waitFor(() => expect(failed).toHaveBeenCalledTimes(1));
  expect(failed.mock.calls[0]![0]).toBe("Could not save your preferences");
});

test("voltar um campo ao padrão grava o valor padrão", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const daemon = setupSettings({ language: "pt-BR", theme: "system" });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  openTab("Aparência");
  const theme = within(dialog.getByRole("radiogroup", { name: "Modo" }));
  fireEvent.click(theme.getByRole("radio", { name: "Escuro" }));
  await waitFor(() => expect(daemon.settings.theme).toBe("dark"));
  fireEvent.click(dialog.getByRole("button", { name: "Restaurar o padrão: Modo" }));
  await waitFor(() => expect(daemon.settings.theme).toBe("system"));
  expect(daemon.merges.at(-1)).toEqual({ theme: "system" });
  expect(document.documentElement.getAttribute("data-av-theme")).toBe("system");
});

test("o que o daemon tem vence a cópia local antiga de uma janela já migrada", async () => {
  setupDaemon();
  const old = JSON.stringify({ language: "pt-BR", theme: "dark" });
  localStorage.setItem("av.settings", old);
  localStorage.setItem(SETTINGS_PREFS_MIGRATED_KEY, "true");
  localStorage.setItem(SETTINGS_BEFORE_FILE_KEY, JSON.stringify({ settings: old, done: true }));
  const daemon = setupSettings({ language: "pt-BR", theme: "system" });
  renderApp();
  await waitFor(() => expect(document.documentElement.getAttribute("data-av-theme")).toBe("system"));
  await waitFor(() => expect(JSON.parse(localStorage.getItem("av.settings")!)).toMatchObject({ theme: "system", language: "pt-BR" }));
  expect(daemon.merges).toEqual([]);
});

test("a migração deixa a cópia antiga e a marca separada sem a foto", async () => {
  setupDaemon();
  const old = JSON.stringify({ language: "pt-BR", theme: "dark" });
  localStorage.setItem("av.settings", old);
  const daemon = setupSettings({ theme: "light" });
  renderApp();
  await waitFor(() => expect(daemon.settings).toMatchObject({ language: "pt-BR", theme: "light" }));
  expect(JSON.parse(localStorage.getItem(SETTINGS_BEFORE_FILE_KEY)!)).toMatchObject({ settings: old });
  expect(localStorage.getItem(SETTINGS_PREFS_MIGRATED_KEY)).toBe("true");
});

const stripe = (name: string) => within(screen.getByRole("group", { name }));

async function moveProjectTo(anchor: string) {
  fireEvent.click(screen.getByRole("button", { name: "Opções da janela Projetos" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Mover para" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: anchor }));
}

test("mover um ícone manda stripePlaces no merge", async () => {
  setupDaemon();
  const daemon = setupSettings({ language: "pt-BR" });
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  await waitFor(() => expect(localStorage.getItem(SETTINGS_PREFS_MIGRATED_KEY)).toBe("true"));
  await moveProjectTo("Direita");
  await waitFor(() => expect(daemon.merges.some((set) => "stripePlaces" in set)).toBe(true));
  expect(daemon.merges.at(-1)!.stripePlaces).toMatchObject({ windows: { projects: { anchor: "right" } } });
  expect(daemon.settings.stripePlaces).toMatchObject({ windows: { projects: { anchor: "right" } } });
});

test("um lugar novo vindo de outra janela muda o ícone de faixa sem recarregar e sem fechar o painel aberto", async () => {
  setupDaemon();
  const initial = placesOf(defaultLayout());
  const daemon = setupSettings({ language: "pt-BR", stripePlaces: initial });
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  await waitFor(() => expect(localStorage.getItem(SETTINGS_PREFS_MIGRATED_KEY)).toBe("true"));
  const panel = screen.getByRole("complementary", { name: "Projetos" });
  const main = document.querySelector("[data-workbench-main]");
  expect(stripe("Esquerda").getByRole("button", { name: "Projetos" }).getAttribute("aria-pressed")).toBe("true");

  const next = {
    ...initial,
    windows: { ...initial.windows, projects: { ...initial.windows.projects!, anchor: "right" as const, order: 0 } },
  };
  await daemon.changeElsewhere({ language: "pt-BR", stripePlaces: next });
  await waitFor(() => expect(stripe("Direita").getByRole("button", { name: "Projetos" })).toBeTruthy());
  expect(stripe("Esquerda").queryByRole("button", { name: "Projetos" })).toBeNull();
  expect(stripe("Direita").getByRole("button", { name: "Projetos" }).getAttribute("aria-pressed")).toBe("true");
  expect(screen.getByRole("complementary", { name: "Projetos" })).toBe(panel);
  expect(document.querySelector("[data-workbench-main]")).toBe(main);
});

test("daemon sem stripePlaces e lugar local mexido publica o lugar local", async () => {
  setupDaemon();
  toolWindows.reload();
  toolWindows.move("projects", "right", 0);
  const daemon = setupSettings({ language: "pt-BR" });
  renderApp();
  await waitFor(() => expect(daemon.settings.stripePlaces).toMatchObject({
    windows: { projects: { anchor: "right" } },
  }));
});

test("daemon com stripePlaces ganha do lugar local e nada é publicado", async () => {
  setupDaemon();
  toolWindows.reload();
  toolWindows.move("projects", "right", 0);
  const daemon = setupSettings({ language: "pt-BR", stripePlaces: placesOf(defaultLayout()) });
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  await waitFor(() => expect(stripe("Esquerda").getByRole("button", { name: "Projetos" })).toBeTruthy());
  expect(stripe("Direita").queryByRole("button", { name: "Projetos" })).toBeNull();
  expect(JSON.parse(localStorage.getItem("av.layout.windows")!).windows.projects.anchor).toBe("left");
  await waitFor(() => expect(localStorage.getItem(SETTINGS_PREFS_MIGRATED_KEY)).toBe("true"));
  // Deixa a abertura terminar (a pronta vem depois da foto) e uma conferência rodar.
  await act(async () => {
    for (let index = 0; index < 20; index++) await Promise.resolve();
  });
  const before = daemon.read.mock.calls.length;
  await act(async () => { window.dispatchEvent(new Event("focus")); });
  await waitFor(() => expect(daemon.read.mock.calls.length).toBeGreaterThan(before));
  expect(daemon.merges).toEqual([]);
  expect(pendingKeys()).toEqual([]);
});
const plugin = (id: string, side?: "left") => ({
  id, dir: `/dados/plugins/${id}`, status: "enabled", enabled: true, has_settings: false, changes: [], runtime: "not_started",
  actions: [{ id: "tela", label: `Tela ${id}`, location: "screen", window: true, ...(side && { side }) }],
}) as unknown as PluginInfo;
const windowOf = (text: string) => screen.queryByText(text)?.closest<HTMLElement>("[data-tool-window]")?.dataset.toolWindow;

async function openScreen(...plugins: PluginInfo[]) {
  setupDaemon();
  const daemon = setupSettings({ language: "pt-BR", stripePlaces: placesOf(defaultLayout()) });
  vi.spyOn(api, "plugins").mockResolvedValue(plugins);
  vi.spyOn(api, "pluginAction").mockImplementation(async (id) => ({ text: `Conteúdo ${id}`, fields: {} }));
  toolWindows.reload();
  renderApp();
  await waitFor(() => expect(localStorage.getItem(SETTINGS_PREFS_MIGRATED_KEY)).toBe("true"));
  act(() => toolWindows.show("plugins"));
  await screen.findByText("Conteúdo um");
  const move = (anchor: "left" | "bottom") => daemon.changeElsewhere({
    language: "pt-BR", stripePlaces: { ...placesOf(defaultLayout()), screens: { "um/tela": { anchor, order: 0 } } },
  });
  return { daemon, move };
}

test("a tela de plugin aberta vai junto quando outra janela move o ícone dela", async () => {
  const { daemon, move } = await openScreen(plugin("um"), plugin("dois"));
  await move("bottom");
  await waitFor(() => expect(windowOf("Conteúdo um")).toBe("pluginsBottom"));
  expect(toolWindows.get().visible).toMatchObject({ left: "projects", right: null, bottom: "pluginsBottom" });
  expect(screen.queryByText("Conteúdo dois")).toBeNull();
  // Só acompanhou: não devolve o lugar como se fosse uma escolha desta janela.
  expect(daemon.merges).toEqual([]);
});

test("se o lado novo já está ocupado aqui, fica o que estava aberto nele e nenhuma outra tela aparece", async () => {
  const { move } = await openScreen(plugin("um"), plugin("dois"));
  await move("left");
  await waitFor(() => expect(screen.queryByText("Conteúdo um")).toBeNull());
  expect(screen.queryByText("Conteúdo dois")).toBeNull();
  expect(toolWindows.get().visible).toMatchObject({ left: "projects", right: null });
});
