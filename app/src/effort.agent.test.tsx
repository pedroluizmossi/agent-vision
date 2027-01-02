import { render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, afterEach, expect, test, vi } from "vitest";
import { api, type AgentInfo, type ModelInfo, type Task } from "@/api";
import { ModelFields } from "@/components/ModelFields";
import { TurnOptionsButton, type TurnBase } from "@/components/ComposerParts";
import { defaultEffort, taskEffort } from "@/lib/effort";
import i18n from "@/lib/i18n";
import { NO_OPTIONS, type TurnOptions } from "@/lib/task-chat";

const model = (patch: Partial<ModelInfo>): ModelInfo => ({
  id: "opus", name: "Opus 5.6", description: null, provider: null, default: true, efforts: ["low", "medium", "high"], default_effort: "medium", ...patch,
});
const models = (...list: ModelInfo[]) => vi.spyOn(api, "models").mockResolvedValue(list);
const wrap = (node: React.ReactNode) =>
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{node}</QueryClientProvider>);

beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "agents").mockResolvedValue([{ kind: "claude_code", available: true } as AgentInfo]);
});
afterEach(() => vi.restoreAllMocks());

const button = (base: Partial<TurnBase>, options: TurnOptions = NO_OPTIONS) =>
  wrap(<TurnOptionsButton line agent="claude_code" base={{ autonomy: "full", model: null, effort: null, ...base }} options={options} setOptions={() => {}} />);

test("o botão do modelo diz o esforço padrão sem abrir o menu, e o distingue do escolhido", async () => {
  models(model({}));
  button({});
  const byDefault = await screen.findByRole("button", { name: "Modelo e esforço: Opus 5.6 · Médio (padrão)" });
  expect(byDefault.textContent).toBe("Opus 5.6 · Médio");
});

test("com o esforço escolhido, ou já gravado pela CLI, o botão não consulta o catálogo", async () => {
  const asked = models(model({}));
  const first = button({ model: "opus", effort: "high" });
  expect(screen.getByRole("button", { name: "Modelo e esforço: opus · Alto" })).toBeTruthy();
  first.unmount();
  const second = button({ model: "opus", effortUsed: "low" });
  expect(screen.getByRole("button", { name: "Modelo e esforço: opus · Baixo (padrão)" })).toBeTruthy();
  second.unmount();
  expect(asked).not.toHaveBeenCalled();

  // O esforço do turno passado não vale para outro modelo: aí conta o padrão dele.
  models(model({}), model({ id: "haiku", name: "Haiku", default: false, default_effort: "high" }));
  button({ model: "opus", effortUsed: "low" }, { model: "haiku" });
  expect(await screen.findByRole("button", { name: "Modelo e esforço (alterados): Haiku · Alto (padrão)" })).toBeTruthy();
});

test("o botão do modelo diz quando a CLI não informa o esforço, e nada quando o modelo não tem níveis", async () => {
  models(model({ default_effort: null }), model({ id: "velho", name: "Haiku 4.5", default: false, efforts: [], default_effort: null }));
  const unknown = button({});
  expect(await screen.findByRole("button", { name: "Modelo e esforço: Opus 5.6 · esforço não informado" })).toBeTruthy();
  unknown.unmount();
  button({ model: "velho" });
  expect(await screen.findByRole("button", { name: "Modelo e esforço: Haiku 4.5" })).toBeTruthy();
});

const fields = (effort: string | null) =>
  wrap(<ModelFields agent="claude_code" enabled model={null} effort={effort} onModelChange={() => {}} onEffortChange={() => {}} />);
const effortField = () => screen.getByRole("combobox", { name: "Esforço" }).textContent;

test("o campo Esforço do preset diz o valor do padrão, o escolhido ou que não se sabe", async () => {
  models(model({}));
  const known = fields(null);
  await waitFor(() => expect(effortField()).toBe("Padrão do agent (Médio)"));
  known.unmount();
  const chosen = fields("high");
  await waitFor(() => expect(effortField()).toBe("Alto"));
  chosen.unmount();
  models(model({ default_effort: null }));
  fields(null);
  await waitFor(() => expect(effortField()).toBe("Padrão do agent (não informado)"));
});

test("sem modelo escolhido vale o esforço preso ao modelo padrão da CLI", () => {
  const catalog = [model({ effort_without_model: "low" })];
  expect(defaultEffort(catalog, null)).toEqual({ effort: "low", chosen: false });
  expect(defaultEffort(catalog, "opus")).toEqual({ effort: "medium", chosen: false });
  expect(defaultEffort([], null)).toBe("unknown");
  expect(defaultEffort(catalog, "digitado-a-mao")).toBe("unknown");
});

test("numa tarefa vale o esforço com que ela rodou, nunca o padrão de hoje", () => {
  const catalog = [model({})];
  const task = (patch: Partial<Task>) => ({ status: "completed", model: null, effort: null, ...patch }) as Task;
  expect(taskEffort(task({ effort_used: "high" }), catalog)).toEqual({ effort: "high", chosen: false });
  // A CLI pode ter rodado com outro nível que o pedido: vale o que ela gravou.
  expect(taskEffort(task({ effort: "max", effort_used: "high" }), catalog)).toEqual({ effort: "high", chosen: true });
  expect(taskEffort(task({ effort: "low" }), catalog)).toEqual({ effort: "low", chosen: true });
  expect(taskEffort(task({}), catalog)).toBe("unknown");
  // Ainda vai responder: conta o padrão de agora, quando o catálogo chegar.
  expect(taskEffort(task({ status: "running" }), undefined)).toBeNull();
  expect(taskEffort(task({ status: "running" }), catalog)).toEqual({ effort: "medium", chosen: false });
  // O Antigravity diz o esforço no id de quem respondeu.
  const agy = [model({ id: "gemini-4-neon", default_effort: "high" })];
  expect(taskEffort(task({ model_used: "gemini-4-neon-low" }), agy)).toEqual({ effort: "low", chosen: false });
});
