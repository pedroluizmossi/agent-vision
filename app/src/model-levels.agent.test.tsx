import { fireEvent, render, screen, waitFor } from "@testing-library/react";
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

test("cada nível escolhe CLI, modelo e esforço no seletor do chat, e grava na hora", async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "modelLevels").mockResolvedValue(levels);
  vi.spyOn(api, "models").mockImplementation(async (agent) => [
    { id: agent === "omp" ? "glm" : "opus", name: agent === "omp" ? "GLM" : "Opus", description: null, provider: null, default: false, efforts: ["low", "high"], default_effort: null },
  ]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", available: true } as AgentInfo, { kind: "omp", available: true } as AgentInfo, { kind: "codex", available: false } as AgentInfo,
  ]);
  const save = vi.spyOn(api, "saveModelLevels").mockImplementation(async (value) => value);
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><ModelLevelsPanel /></QueryClientProvider>);
  expect(await screen.findByText(/Codex não está instalado/)).toBeTruthy();

  fireEvent.click(await screen.findByRole("button", { name: "Nível Leve: Claude Code · haiku · esforço não informado" }));
  fireEvent.click(await screen.findByRole("menuitemradio", { name: "Opus" }));
  await waitFor(() => expect(save).toHaveBeenLastCalledWith({ ...levels, light: { agent: "claude_code", model: "opus", effort: null } }));

  // O menu segue aberto. A outra CLI vem num submenu; a que não está instalada não aparece.
  expect(await screen.findByRole("button", { name: "Nível Leve: Claude Code · Opus · esforço não informado" })).toBeTruthy();
  expect(screen.queryByRole("menuitem", { name: "Codex" })).toBeNull();
  fireEvent.click(await screen.findByRole("menuitem", { name: "Oh My Pi" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "GLM" }));
  await waitFor(() => expect(save).toHaveBeenLastCalledWith({ ...levels, light: { agent: "omp", model: "glm", effort: null } }));
  expect(await screen.findByRole("button", { name: "Nível Leve: Oh My Pi · GLM · esforço não informado" })).toBeTruthy();
});
