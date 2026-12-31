import { fireEvent, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { openSettings, openTab, resetSettingsTest } from "@/test/settings-app";

afterEach(resetSettingsTest);

test("com o armazenamento cheio, mudar uma preferência vale na sessão em vez de derrubar o app", async () => {
  await openSettings();
  const dialog = within(screen.getByRole("dialog", { name: "Configurações" }));
  openTab("Ferramentas");
  const toggle = dialog.getByRole("switch", { name: "Terminal ocupa a área inteira" });
  const before = toggle.getAttribute("aria-checked");
  vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => { throw new DOMException("cheio", "QuotaExceededError"); });
  fireEvent.click(toggle);
  expect(dialog.getByRole("switch", { name: "Terminal ocupa a área inteira" }).getAttribute("aria-checked")).not.toBe(before);
  expect(screen.queryByText("Algo deu errado.")).toBeNull();
});
