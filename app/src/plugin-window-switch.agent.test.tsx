import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { api, type PluginInfo } from "@/api";
import { toolWindows } from "@/lib/tool-windows";
import { act } from "react";
import { renderApp, resetSettingsTest, setupDaemon } from "@/test/settings-app";

afterEach(() => {
  act(() => toolWindows.hide("plugins"));
  resetSettingsTest();
});

const plugin = (id: string): PluginInfo => ({
  id, dir: `/dados/plugins/${id}`, status: "enabled", enabled: true, has_settings: false, changes: [], runtime: "not_started",
  actions: [{ id: "tela", label: `Tela ${id}`, location: "screen", window: true }],
}) as unknown as PluginInfo;

async function openWindow(toolWindowStripes: boolean) {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", toolWindowStripes }));
  vi.spyOn(api, "plugins").mockResolvedValue([plugin("um"), plugin("dois")]);
  vi.spyOn(api, "pluginAction").mockImplementation(async (id) => ({ text: `Conteúdo ${id}`, fields: {} }));
  renderApp();
  await waitFor(() => expect(api.plugins).toHaveBeenCalled());
  act(() => toolWindows.show("plugins"));
  return (await screen.findByText("Conteúdo um")).closest<HTMLElement>("[data-tool-window]")!;
}

test("sem as barras das janelas, a troca entre plugins fica na própria janela", async () => {
  const view = within(await openWindow(false));
  expect(view.getByRole("button", { name: "Tela um" }).getAttribute("aria-pressed")).toBe("true");
  fireEvent.click(view.getByRole("button", { name: "Tela dois" }));
  expect(await view.findByText("Conteúdo dois")).toBeTruthy();
});

test("com as barras, que têm um botão por plugin, a janela não repete as abas", async () => {
  const view = within(await openWindow(true));
  expect(view.queryByRole("button", { name: "Tela dois" })).toBeNull();
});
