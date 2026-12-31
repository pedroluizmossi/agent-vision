import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { SETTINGS_PANELS } from "@/components/settings/panels";
import i18n from "@/lib/i18n";
import { searchSettings } from "@/lib/settings-registry";

beforeEach(() => i18n.changeLanguage("pt-BR"));
afterEach(() => vi.restoreAllMocks());

const show = () => render(<QueryClientProvider client={new QueryClient()}>{SETTINGS_PANELS.worktreeInclude!({})}</QueryClientProvider>);
const toggle = () => screen.getByRole("switch", { name: "Copiar os arquivos do .worktreeinclude para as worktrees" });

test("mostra o que o daemon guarda e grava ao desligar", async () => {
  vi.spyOn(api, "worktreeInclude").mockResolvedValue({ enabled: true });
  const save = vi.spyOn(api, "setWorktreeInclude").mockImplementation(async (enabled) => ({ enabled }));
  show();
  await waitFor(() => expect(toggle().getAttribute("aria-checked")).toBe("true"));
  fireEvent.click(toggle());
  await waitFor(() => expect(toggle().getAttribute("aria-checked")).toBe("false"));
  expect(save).toHaveBeenCalledWith(false);
});

test("a recusa do daemon aparece e a opção fica como estava", async () => {
  vi.spyOn(api, "worktreeInclude").mockResolvedValue({ enabled: true });
  vi.spyOn(api, "setWorktreeInclude").mockRejectedValue(new Error("banco ocupado"));
  show();
  await waitFor(() => expect(toggle().getAttribute("aria-checked")).toBe("true"));
  fireEvent.click(toggle());
  expect((await screen.findByRole("alert")).textContent).toBe("banco ocupado");
  expect(toggle().getAttribute("aria-checked")).toBe("true");
});

test("a busca acha por env, junto das opções de delegar", () => {
  expect(searchSettings("env worktree", i18n.t).find((s) => s.id === "worktreeInclude")).toMatchObject({ kind: "panel", section: "work", topic: "delegate" });
});
