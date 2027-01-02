import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type OrchestrationProfile, type Project, type Task, type WorkflowInfo } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const project = { id: "p", name: "Loja", path: "/home/dev/loja", created_at: "2026-12-30T00:00:00Z" } as Project;
const profile = (id: string, name: string, builtin: boolean): OrchestrationProfile => ({
  id, name, description: "", builtin, isolated: true, max_parallel: 2, retries: 1, corrections: 2, per_task: [], on_finish: [],
});
const recipe = (inputs: WorkflowInfo["inputs"]): WorkflowInfo => ({ name: "orchestrate-standard", title: "Orquestração padrão", steps: 4, permission: "full", errors: [], inputs });
const request = { id: "pedido", type: "text", required: true } as WorkflowInfo["inputs"][number];
let library: WorkflowInfo[];

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  library = [];
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([{ kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true }]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "workflows").mockImplementation(async () => library);
  vi.spyOn(api, "workflowRuns").mockResolvedValue([]);
  vi.spyOn(api, "workflowRun").mockRejectedValue(new Error("ainda não"));
  vi.spyOn(api, "workflowTemplates").mockResolvedValue([{ id: "orchestrate-standard", title: "Orquestração padrão", description: "", steps: 4, source: "version: 3\n" }]);
  vi.spyOn(api, "orchestrationProfiles").mockResolvedValue([profile("fast", "Rápido", true), profile("standard", "Padrão", true), profile("meu", "Com PR no fim", false)]);
  vi.spyOn(api, "createWorkflow").mockImplementation(async (name, source) => {
    library = [recipe([request])];
    return { name, source, hash: "h", diagnostics: [] };
  });
});

afterEach(() => vi.unstubAllGlobals());

async function openForm() {
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/chat?coordinate=true"] }));
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><RouterProvider router={router} /></QueryClientProvider>);
  const form = within(await screen.findByRole("form", { name: "Novo chat" }));
  await form.findByRole("button", { name: "Com PR no fim" });
  return { form, router };
}
type Form = Awaited<ReturnType<typeof openForm>>["form"];
const write = (form: Form, value: string) => fireEvent.input(form.getByRole("textbox", { name: "Mensagem" }), { target: { value } });
const pressed = (form: Form) => form.getAllByRole("button", { pressed: true }).map((b) => b.textContent);

test("a receita nasce do modelo no primeiro uso, roda com o pedido e abre a execução", async () => {
  const run = vi.spyOn(api, "runWorkflow").mockResolvedValue({ id: "r1" } as never);
  const submit = vi.spyOn(api, "submit");
  const { form, router } = await openForm();
  expect(pressed(form), "sem escolher nada, segue a conversa que coordena").toEqual(["Conversar e coordenar"]);
  fireEvent.click(form.getByRole("button", { name: "Padrão" }));
  expect(form.getByText(/Outro agent revisa cada parte, e os problemas voltam a quem fez/)).toBeTruthy();
  expect(form.queryByRole("combobox", { name: "Agent" }), "cada passo diz o próprio modelo").toBeNull();
  write(form, " Integrar a loja ");
  fireEvent.click(form.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(run).toHaveBeenCalledWith("orchestrate-standard", "p", { pedido: "Integrar a loja" }, [], []));
  expect(api.createWorkflow).toHaveBeenCalledWith("orchestrate-standard", "version: 3\n");
  expect(submit).not.toHaveBeenCalled();
  await waitFor(() => expect(router.state.location.href).toMatch(/\/workflows\?.*run=r1/));
});

test("a receita leva os anexos do pedido", async () => {
  const run = vi.spyOn(api, "runWorkflow").mockResolvedValue({ id: "r1" } as never);
  vi.spyOn(api, "uploadPendingAttachment").mockResolvedValue({ name: "0123-tela.txt", path: "/x", mime: "text/plain" });
  localStorage.setItem("av.orchMode", JSON.stringify("orchestrate-standard"));
  const { form } = await openForm();
  write(form, "Integrar");
  const file = new File(["x"], "tela.txt", { type: "text/plain" });
  fireEvent.change(document.querySelector<HTMLInputElement>("form input[type=file]")!, { target: { files: [file] } });
  await form.findByText("tela.txt");
  await waitFor(() => expect((form.getByRole("button", { name: "Enviar" }) as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(form.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(run).toHaveBeenCalledWith("orchestrate-standard", "p", { pedido: "Integrar" }, ["0123-tela.txt"], []));
});

test("a receita que a pessoa mudou é a que vale, e a que pede mais entradas avisa", async () => {
  const run = vi.spyOn(api, "runWorkflow").mockResolvedValue({ id: "r1" } as never);
  library = [recipe([request, { ...request, id: "ramo" }])];
  localStorage.setItem("av.orchMode", JSON.stringify("orchestrate-standard"));
  const { form } = await openForm();
  expect(pressed(form)).toEqual(["Padrão"]);
  write(form, "Integrar");
  fireEvent.click(form.getByRole("button", { name: "Enviar" }));
  expect(await form.findByText("Esta receita pede mais do que o pedido. Rode por Workflows.")).toBeTruthy();
  expect(run).not.toHaveBeenCalled();
  expect(api.createWorkflow).not.toHaveBeenCalled();
  expect(form.getByDisplayValue("Integrar"), "o pedido continua escrito").toBeTruthy();
});

test("o perfil próprio de antes continua escolhido e vai para o plano", async () => {
  localStorage.setItem("av.orchProfile", JSON.stringify("meu"));
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...taskDefaults, id: "t1", agent: "claude_code", prompt: "x", cwd: project.path } as unknown as Task);
  const { form } = await openForm();
  expect(pressed(form)).toEqual(["Com PR no fim"]);
  write(form, "Integrar");
  fireEvent.click(form.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledOnce());
  expect(submit.mock.calls[0]![0].meta).toEqual({ "orchestration.role": "direct", "orchestration.profile": "meu" });
});

test("a receita recebe as referências à parte do texto", async () => {
  const run = vi.spyOn(api, "runWorkflow").mockResolvedValue({ id: "r1" } as never);
  const read = { kind: "git" as const, label: "", text: "Branch: main", target: { kind: "git" as const } };
  vi.spyOn(api, "resolveContext").mockResolvedValue({ items: [read] });
  localStorage.setItem("av.orchMode", JSON.stringify("orchestrate-standard"));
  const { form } = await openForm();
  write(form, "@");
  fireEvent.click(await screen.findByRole("option", { name: "Alterações do Git" }));
  write(form, "Integrar");
  await waitFor(() => expect((form.getByRole("button", { name: "Enviar" }) as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(form.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(run).toHaveBeenCalledWith("orchestrate-standard", "p", { pedido: "Integrar" }, [], [{ type: "reference", ...read }]));
});
