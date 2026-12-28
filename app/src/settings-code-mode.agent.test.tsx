import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { CodeModePanel } from "@/components/settings/CodeModePanel";
import i18n from "@/lib/i18n";
import { SETTINGS } from "@/lib/settings-registry";

const file = "/home/u/.claude/settings.json";

beforeEach(() => i18n.changeLanguage("pt-BR"));
afterEach(() => vi.restoreAllMocks());

const show = () => render(<QueryClientProvider client={new QueryClient()}><CodeModePanel /></QueryClientProvider>);
const toggle = () => screen.getByRole("switch", { name: "Abrir conversas novas em Code Mode" });

test("nasce desligado, grava no daemon e explica o que muda", async () => {
  vi.spyOn(api, "codeMode").mockResolvedValue({ enabled: false, blocked_by: [] });
  const save = vi.spyOn(api, "setCodeMode").mockImplementation(async (enabled) => ({ enabled, blocked_by: [] }));
  show();
  await waitFor(() => expect(toggle().getAttribute("aria-disabled")).not.toBe("true"));
  expect(toggle().getAttribute("aria-checked")).toBe("false");
  expect(screen.getByText(/^Experimental\. Vale para as tarefas e os chats novos.*só aparecem quando ele termina\.$/)).toBeTruthy();
  fireEvent.click(toggle());
  await waitFor(() => expect(toggle().getAttribute("aria-checked")).toBe("true"));
  expect(save).toHaveBeenCalledWith(true);
  expect(screen.queryByRole("status")).toBeNull();
});

test("ligado, avisa qual settings.json o impede; desligado, não", async () => {
  vi.spyOn(api, "codeMode").mockResolvedValue({ enabled: false, blocked_by: [file] });
  vi.spyOn(api, "setCodeMode").mockImplementation(async (enabled) => ({ enabled, blocked_by: [file] }));
  show();
  await waitFor(() => expect(toggle().getAttribute("aria-disabled")).not.toBe("true"));
  expect(screen.queryByRole("status")).toBeNull();
  fireEvent.click(toggle());
  expect((await screen.findByRole("status")).textContent).toContain(file);
});

test("a recusa do daemon aparece e a opção fica como estava", async () => {
  vi.spyOn(api, "codeMode").mockResolvedValue({ enabled: false, blocked_by: [] });
  vi.spyOn(api, "setCodeMode").mockRejectedValue(new Error("banco ocupado"));
  show();
  await waitFor(() => expect(toggle().getAttribute("aria-disabled")).not.toBe("true"));
  fireEvent.click(toggle());
  expect((await screen.findByRole("alert")).textContent).toBe("banco ocupado");
  expect(toggle().getAttribute("aria-checked")).toBe("false");
});

test("está na busca, na seção Agents e modelos", () => {
  expect(SETTINGS.find((s) => s.id === "codeMode")).toMatchObject({ kind: "panel", section: "models", label: "codeMode.title" });
});
