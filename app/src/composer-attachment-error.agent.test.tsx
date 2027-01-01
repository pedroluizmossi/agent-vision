// O aviso de um anexo recusado é sobre o que se ia mandar: depois do envio ele não fica embaixo do campo.
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const ts = new Date().toISOString();
const task: Task = {
  ...taskDefaults, id: "55555555-2222-3333-4444-555555555555", agent: "claude_code", prompt: "monte o relatório",
  cwd: "/home/dev/projeto", autonomy: "full", status: "completed", created_at: ts, started_at: ts, finished_at: ts,
  session_id: "s1", turns: 1, exit_code: 0, cost_usd: null, summary: "Pronto.", retry_of: null,
};

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
});

afterEach(() => vi.unstubAllGlobals());

test("o aviso de arquivo grande some quando a mensagem é enviada sem ele", async () => {
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue({ ...task, status: "running" });
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }))} />
    </QueryClientProvider>,
  );
  const field = await screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Continuar a conversa" });
  const big = new File(["x"], "video.mp4", { type: "video/mp4" });
  Object.defineProperty(big, "size", { value: 11 << 20 });
  fireEvent.change(document.querySelector<HTMLInputElement>('input[type="file"]')!, { target: { files: [big] } });
  expect(await screen.findAllByText(/video\.mp4/)).not.toHaveLength(0);

  fireEvent.input(field, { target: { value: "segue sem o vídeo" } });
  await waitFor(() => expect(screen.getByRole<HTMLButtonElement>("button", { name: "Enviar ao agent" }).disabled).toBe(false));
  fireEvent.click(screen.getByRole("button", { name: "Enviar ao agent" }));
  await waitFor(() => expect(send).toHaveBeenCalled());
  // O anúncio para o leitor de tela guarda o último texto falado: conta só o que está à vista.
  await waitFor(() => expect(screen.queryAllByText(/video\.mp4/, { ignore: "[data-ui-sdk-announcer]" })).toHaveLength(0));
});
