// O diálogo de perfis de orquestração: confirmar antes de apagar, ids de etapa únicos, erro no formulário e textos por idioma.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { toast } from "@ui-sdk/react/toast";
import i18n from "i18next";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Bot, type OrchestrationProfile, type OrchestrationStage } from "@/api";
import { OrchestrationProfilesDialog } from "@/components/orchestration/OrchestrationProfilesDialog";
import "@/lib/i18n";

const stage = (id: string, label: string): OrchestrationStage =>
  ({ id, label, kind: { type: "bot", bot_id: "b1", prompt: "abra" }, gate: "ask", on_failure: "block" });

const mine: OrchestrationProfile = {
  id: "meu", name: "Meu fluxo", description: "", builtin: false, isolated: true, max_parallel: 4, retries: 1, corrections: 1,
  per_task: [
    { id: "implement", label: "Implementar", kind: { type: "implement" }, gate: "auto", on_failure: "retry" },
    { id: "review", label: "Olhar da Ana", kind: { type: "review" }, gate: "ask", on_failure: "skip" },
    { id: "integrate", label: "Integrar", kind: { type: "integrate" }, gate: "auto", on_failure: "block" },
  ],
  on_finish: [stage("finish-1", "Primeira"), stage("finish-2", "Segunda")],
};
const fast: OrchestrationProfile = {
  ...mine, id: "fast", name: "Rápido", description: "Pula o revisor técnico e humano: implementa em paralelo e integra direto.",
  builtin: true, per_task: [mine.per_task[0], mine.per_task[2]], on_finish: [],
};

beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "orchestrationProfiles").mockResolvedValue([fast, mine]);
  vi.spyOn(api, "bots").mockResolvedValue([{ id: "b1", name: "Publicador" } as unknown as Bot]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
});

afterEach(async () => {
  vi.restoreAllMocks();
  await i18n.changeLanguage("pt-BR");
});

async function open(title = "Perfis de orquestração", button = "Perfis") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><OrchestrationProfilesDialog /></QueryClientProvider>);
  fireEvent.click(screen.getByRole("button", { name: button }));
  return within(await screen.findByRole("dialog", { name: title }));
}

/** Como o daemon: recusa etapa com id repetido (`orchestration_profiles.rs`). */
const daemonSave = () => vi.spyOn(api, "saveOrchestrationProfile").mockImplementation(async (input) => {
  const ids = input.on_finish.map((s) => s.id);
  if (new Set(ids).size !== ids.length) throw new Error("identificador de etapa duplicado");
  return { ...mine, ...input, id: "meu" } as OrchestrationProfile;
});

test("apagar um perfil pede confirmação, e cancelar não apaga", async () => {
  const remove = vi.spyOn(api, "deleteOrchestrationProfile").mockResolvedValue(undefined);
  const dialog = await open();
  const ask = async () => {
    fireEvent.click(await dialog.findByRole("button", { name: "Apagar o perfil Meu fluxo" }));
    return within(await screen.findByRole("alertdialog", { name: "Apagar o perfil Meu fluxo?" }));
  };
  fireEvent.click((await ask()).getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(remove).not.toHaveBeenCalled();
  fireEvent.click((await ask()).getByRole("button", { name: "Apagar" }));
  await waitFor(() => expect(remove).toHaveBeenCalledWith("meu"));
});

test("a falha ao apagar um perfil avisa com o motivo, e ele continua na lista", async () => {
  vi.spyOn(api, "deleteOrchestrationProfile").mockRejectedValue(new Error("perfil em uso por um plano"));
  const error = vi.spyOn(toast, "error");
  const dialog = await open();
  fireEvent.click(await dialog.findByRole("button", { name: "Apagar o perfil Meu fluxo" }));
  const confirm = within(await screen.findByRole("alertdialog", { name: "Apagar o perfil Meu fluxo?" }));
  fireEvent.click(confirm.getByRole("button", { name: "Apagar" }));
  await waitFor(() => expect(error).toHaveBeenCalledWith("Não foi possível apagar o perfil", { description: "perfil em uso por um plano" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(dialog.getByText("Meu fluxo")).toBeTruthy();
  // Dá para tentar de novo.
  await waitFor(() => expect(dialog.getByRole("button", { name: "Apagar o perfil Meu fluxo" })).toHaveProperty("disabled", false));
});

test.each([[["Primeira"]], [["Segunda"]], [["Segunda", "Primeira"]]])("tirar %j e adicionar etapas mantém os ids únicos e salva", async (gone) => {
  const save = daemonSave();
  const dialog = await open();
  fireEvent.click(await dialog.findByRole("button", { name: "Editar o perfil Meu fluxo" }));
  for (const label of gone) fireEvent.click(dialog.getByRole("button", { name: `Tirar a etapa ${label}` }));
  const add = dialog.getByRole("button", { name: "Adicionar etapa" });
  await waitFor(() => expect(add).toHaveProperty("disabled", false));
  fireEvent.click(add);
  fireEvent.click(add);
  fireEvent.click(dialog.getByRole("button", { name: "Salvar perfil" }));
  await waitFor(() => expect(save).toHaveBeenCalledTimes(1));
  const ids = save.mock.calls[0][0].on_finish.map((s) => s.id);
  expect(ids).toHaveLength(4 - gone.length);
  expect(new Set(ids).size).toBe(ids.length);
  // Salvou: volta à lista.
  await dialog.findByRole("button", { name: "Novo perfil" });
});

test("o erro ao salvar aparece no formulário, que continua aberto", async () => {
  vi.spyOn(api, "saveOrchestrationProfile").mockRejectedValue(new Error("no máximo 12 etapas por seção"));
  const dialog = await open();
  fireEvent.click(await dialog.findByRole("button", { name: "Editar o perfil Meu fluxo" }));
  fireEvent.click(dialog.getByRole("button", { name: "Salvar perfil" }));
  expect((await dialog.findByRole("alert")).textContent).toBe("no máximo 12 etapas por seção");
  expect(dialog.getByDisplayValue("Meu fluxo")).toBeTruthy();
  // Voltar e abrir de novo não traz o erro antigo.
  fireEvent.click(dialog.getByRole("button", { name: "Voltar" }));
  fireEvent.click(await dialog.findByRole("button", { name: "Editar o perfil Meu fluxo" }));
  expect(dialog.queryByRole("alert")).toBeNull();
});

test("dá para apagar o número e digitar outro, e só um inteiro na faixa é salvo", async () => {
  const save = daemonSave();
  const dialog = await open();
  fireEvent.click(await dialog.findByRole("button", { name: "Editar o perfil Meu fluxo" }));
  const parallel = dialog.getAllByRole<HTMLInputElement>("spinbutton")[0]!;
  const type = (value: string) => fireEvent.input(parallel, { target: { value } });
  type("");
  expect(parallel.value).toBe("");
  type("8");
  expect(parallel.value).toBe("8");
  type("2.5");
  fireEvent.blur(parallel);
  expect(parallel.value).toBe("2");
  fireEvent.click(dialog.getByRole("button", { name: "Salvar perfil" }));
  await waitFor(() => expect(save.mock.calls[0]![0]).toMatchObject({ max_parallel: 2 }));
});

test("em inglês, o embutido e a cópia saem traduzidos, e o perfil gravado fica como está", async () => {
  await i18n.changeLanguage("en");
  const save = daemonSave();
  const dialog = await open("Orchestration profiles", "Profiles");
  expect(await dialog.findByText("Fast")).toBeTruthy();
  expect(dialog.getByText("Implement")).toBeTruthy();
  expect(dialog.queryByText("Rápido")).toBeNull();
  expect(dialog.getByText("Olhar da Ana")).toBeTruthy();

  // Editar em outro idioma devolve as etapas gravadas sem mudar rótulo nem regra.
  fireEvent.click(dialog.getByRole("button", { name: "Edit the profile Meu fluxo" }));
  fireEvent.click(dialog.getByRole("button", { name: "Save profile" }));
  await waitFor(() => expect(save).toHaveBeenCalledTimes(1));
  expect(save.mock.calls[0][0]).toMatchObject({ id: "meu", per_task: mine.per_task, on_finish: mine.on_finish });

  fireEvent.click((await dialog.findAllByRole("button", { name: "Duplicate" }))[0]);
  expect(dialog.getByDisplayValue("Fast (copy)")).toBeTruthy();
  fireEvent.click(dialog.getByRole("button", { name: "Add stage" }));
  expect(dialog.getByDisplayValue(/^Open a PR for `\{plan\.title\}`/)).toBeTruthy();
});
