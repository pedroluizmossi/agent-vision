import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { api, type AgentInfo, type ModelLevels } from "@/api";
import { ModelLevelsPanel } from "@/components/settings/ModelLevelsPanel";
import i18n from "@/lib/i18n";

const levels: ModelLevels = {
  light: { agent: "claude_code", model: "haiku", effort: null },
  standard: { agent: "claude_code", model: "sonnet", effort: null },
  strong: { agent: "codex", model: null, effort: null },
};

afterEach(() => vi.restoreAllMocks());

test("trocar a CLI de um nível limpa o modelo, e só salvar grava", async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "modelLevels").mockResolvedValue(levels);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", available: true } as AgentInfo, { kind: "omp", available: true } as AgentInfo, { kind: "codex", available: false } as AgentInfo,
  ]);
  const save = vi.spyOn(api, "saveModelLevels").mockImplementation(async (value) => value);
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><ModelLevelsPanel /></QueryClientProvider>);
  const light = within(await screen.findByRole("group", { name: "Leve" }));
  expect(await within(screen.getByRole("group", { name: "Forte" })).findByText(/Codex não está instalado/)).toBeTruthy();
  fireEvent.click(light.getByRole("combobox", { name: "CLI do nível Leve" }));
  fireEvent.click(await screen.findByRole("option", { name: "Oh My Pi" }));
  expect(save).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Salvar níveis" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith({ ...levels, light: { agent: "omp", model: null, effort: null } }));
});
