import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { fireEvent, render, renderHook, screen, waitFor } from "@testing-library/react";
import type { PluginInfo } from "@/api";
import { Markdown } from "@/components/Content";
import type { BrowserLinks } from "@/lib/browser-address";
import i18n from "@/lib/i18n";
import { openExternal } from "@/lib/links";
import { subscribePluginWindowOpen } from "@/lib/mcp-apps";
import { useLinksInBrowser } from "@/lib/native-browser";

const PR = "https://github.com/dono/app/pull/36";
const SERVICE = "http://localhost:3000";
const plugins = [{ id: "browser", status: "enabled", embedded: true, actions: [{ id: "panel", label: "Navegador", location: "screen", native_browser: true }] }] as PluginInfo[];

let tabs: { id: string; url: string; tasks: string[] }[] = [];
let failing = false;
const invoke = vi.fn(async (command: string, _args?: unknown) => {
  if (command === "browser_tabs") return tabs;
  if (command === "browser_open" && failing) throw new Error("no máximo 32 abas");
  return command === "browser_open" ? "aba-1" : null;
});
const sent = (command: string) => invoke.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const shown = vi.fn();
let stop = () => {};

beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
  tabs = [];
  failing = false;
  invoke.mockClear();
  shown.mockClear();
  stop = subscribePluginWindowOpen(shown);
  Object.assign(window, { __TAURI__: { core: { invoke } } });
});
afterEach(() => {
  stop();
  Reflect.deleteProperty(window, "__TAURI__");
  vi.restoreAllMocks();
});

const use = (links: BrowserLinks, { wanted = true, online = true } = {}) => renderHook(() => useLinksInBrowser(plugins, wanted, links, online));
const click = (url: string, init?: MouseEventInit) => {
  const { unmount } = render(<button onClick={() => void openExternal(url)}>abrir</button>);
  fireEvent.click(screen.getByText("abrir"), init);
  unmount();
};

test("o link abre numa aba do Navegador e mostra o painel; com Ctrl, vai ao navegador do sistema", async () => {
  use("all");
  click(PR);
  await waitFor(() => expect(shown).toHaveBeenCalledWith("browser"));
  expect(sent("browser_open")).toEqual([{ url: PR }]);
  expect(sent("open_url")).toEqual([]);
  click(PR, { ctrlKey: true });
  await waitFor(() => expect(sent("open_url")).toEqual([{ url: PR }]));
  expect(sent("browser_open")).toHaveLength(1);
});

test("só os desta máquina: a porta do serviço fica no app, e o Ctrl inverte os dois", async () => {
  use("local");
  click(SERVICE);
  await waitFor(() => expect(sent("browser_open")).toEqual([{ url: SERVICE + "/" }]));
  click(PR);
  await waitFor(() => expect(sent("open_url")).toEqual([{ url: PR }]));
  click("https://localhost.fora.com/");
  await waitFor(() => expect(sent("open_url")).toHaveLength(2));
  click(PR, { ctrlKey: true });
  await waitFor(() => expect(sent("browser_open")).toHaveLength(2));
});

test("a sua aba que já está no endereço volta à frente, e a de um agent não é tomada", async () => {
  tabs = [{ id: "do-agent", url: SERVICE + "/", tasks: ["t1"] }];
  use("all");
  click(SERVICE);
  await waitFor(() => expect(sent("browser_open")).toHaveLength(1));
  tabs.push({ id: "minha", url: SERVICE + "/", tasks: [] });
  click(SERVICE);
  await waitFor(() => expect(sent("browser_select")).toEqual([{ id: "minha" }]));
  expect(sent("browser_open")).toHaveLength(1);
});

test("sem como abrir no app, o link vai ao navegador do sistema", async () => {
  const off = use("system");
  click(PR);
  await waitFor(() => expect(sent("open_url")).toHaveLength(1));
  off.unmount();
  use("all", { online: false }).unmount();
  use("all", { wanted: false });
  click(PR);
  await waitFor(() => expect(sent("open_url")).toHaveLength(2));
  use("all");
  failing = true;
  vi.spyOn(console, "warn").mockImplementation(() => {});
  click(PR);
  await waitFor(() => expect(sent("open_url")).toHaveLength(3));
  // Atrás de um diálogo, o painel não apareceria.
  failing = false;
  const dialog = document.createElement("div");
  dialog.dataset.slot = "dialog-content";
  document.body.append(dialog);
  click(PR);
  await waitFor(() => expect(sent("open_url")).toHaveLength(4));
  dialog.remove();
  expect(shown).not.toHaveBeenCalled();
});

test("o link da conversa ainda pede confirmação, e depois abre no app", async () => {
  use("all");
  render(<Markdown text={`Veja o [PR](${PR}).`} />);
  fireEvent.click(await screen.findByRole("button", { name: "PR" }));
  await screen.findByRole("dialog", { name: "Abrir link externo?" });
  expect(sent("browser_open")).toEqual([]);
  fireEvent.click(screen.getByRole("button", { name: "Abrir no app" }));
  await waitFor(() => expect(sent("browser_open")).toEqual([{ url: PR }]));
  expect(sent("open_url")).toEqual([]);
});

test("a confirmação também abre o link fora do app", async () => {
  use("all");
  render(<Markdown text={`Veja o [PR](${PR}).`} />);
  fireEvent.click(await screen.findByRole("button", { name: "PR" }));
  fireEvent.click(await screen.findByRole("button", { name: "Abrir fora do app" }));
  await waitFor(() => expect(sent("open_url")).toEqual([{ url: PR }]));
  expect(sent("browser_open")).toEqual([]);
});

test("sem preferir o Navegador, a confirmação só tem um jeito de abrir", async () => {
  use("local");
  render(<Markdown text={`Veja o [PR](${PR}).`} />);
  fireEvent.click(await screen.findByRole("button", { name: "PR" }));
  await screen.findByRole("button", { name: "Abrir link" });
  expect(screen.queryByRole("button", { name: "Abrir fora do app" })).toBeNull();
});
