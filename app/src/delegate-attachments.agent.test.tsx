import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { toast } from "@ui-sdk/react/toast";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const task: Task = { ...taskDefaults,
  id: "abcdef12-2222-3333-4444-555555555555", agent: "claude_code", prompt: "corrija", cwd: "/projetos/app",
  role: null, model: null, autonomy: "full", status: "queued", created_at: new Date().toISOString(), started_at: null,
  finished_at: null, exit_code: null, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1,
};
const file = new File(["falhou"], "erro.log", { type: "text/plain" });
let uploads: ReturnType<typeof mockUploads>;

function mockUploads() {
  let n = 0;
  return vi.spyOn(api, "uploadPendingAttachment").mockImplementation(async () => {
    n += 1;
    return { name: `a${n}.log`, path: `/dados/pending/a${n}.log`, mime: "text/plain" };
  });
}

beforeEach(() => {
  uploads = mockUploads();
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, queued: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "app", path: "/projetos/app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue({ branch: "main", head: "abc", files: [] } as never);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
  ]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true, openFiles: false }));
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function openDialog() {
  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  return screen.findByRole("dialog", { name: "Delegar tarefa" });
}

async function openWithPrompt() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);
  const root = await openDialog();
  const dialog = within(root);
  const prompt = dialog.getByRole("textbox", { name: "Instruções" });
  fireEvent.input(prompt, { target: { value: "corrija" } });
  return { root, dialog, prompt };
}

const send = async (dialog: ReturnType<typeof within>) => {
  const button = dialog.getByRole("button", { name: "Delegar" });
  await waitFor(() => expect(button).toHaveProperty("disabled", false));
  fireEvent.click(button);
};

test("arquivo escolhido vai com a tarefa, e o envio espera ele ser guardado", async () => {
  const submit = vi.spyOn(api, "submit").mockResolvedValue(task);
  let finish = () => {};
  uploads.mockImplementationOnce(() => new Promise((resolve) => {
    finish = () => resolve({ name: "a1.log", path: "/p/a1.log", mime: "text/plain" });
  }));
  const { root, dialog } = await openWithPrompt();
  expect(dialog.getByRole("button", { name: "Anexar arquivo" })).toBeTruthy();
  fireEvent.change(root.querySelector('input[type="file"]')!, { target: { files: [file] } });
  await dialog.findByRole("button", { name: "Tirar erro.log" });
  expect(dialog.getByRole("button", { name: "Delegar" })).toHaveProperty("disabled", true);
  finish();
  await send(dialog);
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ attachments: ["a1.log"] })));
});

test("colar e arrastar anexam, fechar o diálogo mantém e dá para tirar", async () => {
  const { dialog, prompt } = await openWithPrompt();
  fireEvent.paste(prompt, { clipboardData: { files: [file] } });
  await dialog.findByRole("button", { name: "Tirar erro.log" });
  fireEvent.drop(prompt, { dataTransfer: { files: [new File(["x"], "b.txt", { type: "text/plain" })], types: ["Files"] } });
  await dialog.findByRole("button", { name: "Tirar b.txt" });
  fireEvent.click(dialog.getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const again = within(await openDialog());
  fireEvent.click(again.getByRole("button", { name: "Tirar b.txt" }));
  await waitFor(() => expect(again.queryByRole("button", { name: "Tirar b.txt" })).toBeNull());
  expect(again.getByRole("button", { name: "Tirar erro.log" })).toBeTruthy();
});

test("binário também vai com a tarefa", async () => {
  const submit = vi.spyOn(api, "submit").mockResolvedValue(task);
  uploads.mockResolvedValueOnce({ name: "a1.xlsx", path: "/p/a1.xlsx", mime: "application/octet-stream" });
  const { root, dialog } = await openWithPrompt();
  const input = root.querySelector<HTMLInputElement>('input[type="file"]')!;
  expect(input.accept).toBe("");
  const sheet = new File(["PK"], "vendas.xlsx", { type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" });
  fireEvent.change(input, { target: { files: [sheet] } });
  await dialog.findByRole("button", { name: "Tirar vendas.xlsx" });
  expect(uploads).toHaveBeenLastCalledWith(sheet);
  await send(dialog);
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ attachments: ["a1.xlsx"] })));
});

test("arquivo recusado mostra o motivo", async () => {
  uploads.mockRejectedValueOnce(new Error("anexo vazio"));
  const { dialog, prompt } = await openWithPrompt();
  fireEvent.paste(prompt, { clipboardData: { files: [file] } });
  expect((await dialog.findByRole("alert")).textContent).toContain("anexo vazio");
});

test("o aviso de um arquivo recusado não volta ao reabrir o diálogo", async () => {
  uploads.mockRejectedValueOnce(new Error("anexo vazio"));
  const { dialog, prompt } = await openWithPrompt();
  fireEvent.paste(prompt, { clipboardData: { files: [file] } });
  await dialog.findByRole("alert");
  fireEvent.click(dialog.getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const again = within(await openDialog());
  expect(again.queryByRole("alert")).toBeNull();
});

test("na comparação cada tarefa leva a própria cópia", async () => {
  const submit = vi.spyOn(api, "submit").mockResolvedValue(task);
  const { dialog, prompt } = await openWithPrompt();
  fireEvent.click(await dialog.findByRole("checkbox", { name: /Codex/ }));
  fireEvent.paste(prompt, { clipboardData: { files: [file] } });
  await dialog.findByRole("button", { name: "Tirar erro.log" });
  await send(dialog);
  await waitFor(() => expect(submit).toHaveBeenCalledTimes(2));
  expect(submit.mock.calls.map(([spec]) => spec.attachments)).toEqual([["a1.log"], ["a2.log"]]);
});

test("depois de um envio que falhou, os arquivos são guardados de novo", async () => {
  const submit = vi.spyOn(api, "submit").mockRejectedValueOnce(new Error("recusado")).mockResolvedValue(task);
  const { dialog, prompt } = await openWithPrompt();
  fireEvent.paste(prompt, { clipboardData: { files: [file] } });
  await dialog.findByRole("button", { name: "Tirar erro.log" });
  await send(dialog);
  await dialog.findByText(/recusado/);
  await send(dialog);
  await waitFor(() => expect(submit).toHaveBeenCalledTimes(2));
  expect(submit.mock.calls[1][0].attachments).toEqual(["a2.log"]);
});

test("um agent recusado na comparação não faz a tarefa principal ser criada de novo", async () => {
  const refused = vi.spyOn(toast, "error");
  const submit = vi.spyOn(api, "submit").mockImplementation(async (spec) => {
    if (spec.agent === "codex") throw new Error("modelo bloqueado");
    return task;
  });
  vi.spyOn(api, "projectGit").mockResolvedValue({ branch: "main", head: { id: "abc" }, files: [] } as never);
  const { dialog } = await openWithPrompt();
  fireEvent.click(await dialog.findByRole("checkbox", { name: /Codex/ }));
  await send(dialog);
  // A que nasceu segue, e a recusa aparece com o motivo.
  await waitFor(() => expect(refused).toHaveBeenCalledWith("Não foi para: Codex", { description: "Codex: modelo bloqueado" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Delegar tarefa" })).toBeNull());
  expect(submit.mock.calls.map(([spec]) => spec.agent)).toEqual(["claude_code", "codex"]);
});

test("depois de citar um arquivo num pedido do histórico, ↑ não apaga o que foi escrito", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([{ ...task, id: "t1", prompt: "pedido novo" }, { ...task, id: "t2", prompt: "pedido velho" }]);
  vi.spyOn(api, "projectFileIndex").mockResolvedValue({ files: ["src/a.ts"], truncated: false } as never);
  render(<QueryClientProvider client={new QueryClient()}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);
  const dialog = within(await openDialog());
  const prompt = dialog.getByRole("textbox", { name: "Instruções" }) as HTMLTextAreaElement;
  await waitFor(() => {
    fireEvent.keyDown(prompt, { key: "ArrowUp" });
    expect(prompt.value).toBe("pedido novo");
  });
  fireEvent.click(dialog.getByRole("button", { name: "Inserir referência" }));
  fireEvent.click(await screen.findByText("src/a.ts"));
  await waitFor(() => expect(prompt.value).toContain("src/a.ts"));
  const edited = prompt.value;
  fireEvent.keyDown(prompt, { key: "ArrowUp" });
  expect(prompt.value).toBe(edited);
});

test("a skill escolhida num pedido abandonado não vai no próximo", async () => {
  vi.spyOn(api, "connections").mockResolvedValue([]);
  vi.spyOn(api, "skills").mockResolvedValue([{ name: "pdf", description: "Lê PDFs", everywhere: false }] as never);
  const submit = vi.spyOn(api, "submit").mockResolvedValue(task);
  const { dialog } = await openWithPrompt();
  fireEvent.click(await dialog.findByRole("button", { name: "pdf" }));
  fireEvent.click(dialog.getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const again = within(await openDialog());
  expect((await again.findByRole("button", { name: "pdf" })).getAttribute("aria-pressed")).toBe("false");
  await send(again);
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(submit.mock.calls[0]![0]).not.toHaveProperty("skills");
});
