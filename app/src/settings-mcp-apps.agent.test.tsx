import { afterEach, expect, test } from "vitest";
import { screen, waitFor } from "@testing-library/react";
import { loadUserSettings } from "@/lib/user-settings";
import { check, openSettings, openTab, resetSettingsTest } from "@/test/settings-app";

afterEach(resetSettingsTest);

test("interfaces de MCP Apps e Navegador na janela: ligados por padrão, desligados pela aba Conversa e validados na leitura", async () => {
  await openSettings();
  expect(loadUserSettings()).toMatchObject({ mcpApps: true, nativeBrowser: true });
  openTab("Conversa");
  await screen.findByRole("switch", { name: "Mostrar interfaces de MCP Apps" });
  await check("Mostrar interfaces de MCP Apps", false);
  await waitFor(() => expect(loadUserSettings()).toMatchObject({ mcpApps: false, nativeBrowser: true }));
  await check("Navegador dentro da janela", false);
  await waitFor(() => expect(loadUserSettings()).toMatchObject({ mcpApps: false, nativeBrowser: false }));
  localStorage.setItem("av.settings", JSON.stringify({ mcpApps: "sim", nativeBrowser: 1 }));
  expect(loadUserSettings()).toMatchObject({ mcpApps: true, nativeBrowser: true });
});
