import { afterEach, expect, test } from "vitest";
import { screen, waitFor } from "@testing-library/react";
import { loadUserSettings } from "@/lib/user-settings";
import { check, openSettings, openTab, option, resetSettingsTest, run } from "@/test/settings-app";

afterEach(resetSettingsTest);

test("interfaces de ferramentas e Navegador na janela: padrão, mudança nas Configurações e leitura do que versões antigas gravaram", async () => {
  await openSettings();
  expect(loadUserSettings()).toMatchObject({ mcpApps: "line", nativeBrowser: true });
  openTab("Conversa");
  openTab("Resultado das ferramentas");
  expect(screen.getByText("Interfaces de ferramentas")).toBeTruthy();
  openTab("Ferramentas");
  openTab("Navegador");
  await screen.findByRole("switch", { name: "Navegador dentro da janela" });
  await check("Navegador dentro da janela", false);
  await waitFor(() => expect(loadUserSettings()).toMatchObject({ mcpApps: "line", nativeBrowser: false }));
  // Até a 0.39.0 a preferência era ligada ou desligada: quem desligou continua sem nada.
  for (const [saved, now] of [[false, "off"], [true, "line"], ["full", "full"], ["sim", "line"]]) {
    localStorage.setItem("av.settings", JSON.stringify({ mcpApps: saved, nativeBrowser: 1 }));
    expect(loadUserSettings()).toMatchObject({ mcpApps: now, nativeBrowser: true });
  }
  await check("Acompanhar o agent no navegador", false);
  await waitFor(() => expect(loadUserSettings()).toMatchObject({ browserFollow: false }));
  await run(option("Abas do navegador", "Na lateral"));
  await waitFor(() => expect(loadUserSettings()).toMatchObject({ browserTabs: "side" }));
  await run(option("Abrir links no Navegador", "Só desta máquina"));
  await waitFor(() => expect(loadUserSettings()).toMatchObject({ browserLinks: "local" }));
  localStorage.setItem("av.settings", JSON.stringify({ browserFollow: 0, browserSearch: "altavista", browserTabs: "embaixo", browserLinks: true }));
  expect(loadUserSettings()).toMatchObject({ browserFollow: true, browserSearch: "google", browserTabs: "top", browserLinks: "all" });
});
