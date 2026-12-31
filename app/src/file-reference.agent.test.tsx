import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("@ no prompt abre o seletor e insere arquivo e pasta no cursor", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  const index = vi.spyOn(api, "projectFileIndex").mockResolvedValue({
    files: ["app/src/api.ts", "app/src/utils/other.ts", "README.md", "src/components/Board.tsx", "src/lib/board.ts"],
    truncated: false,
  });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  const field = dialog.getByRole<HTMLTextAreaElement>("textbox", { name: "Instruções" });
  {
    const result = await agent.act({ steps: [{ ref: "Instruções", action: "setValue", args: ["revise "] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  {
    const result = await agent.act({ steps: [{ ref: "Instruções", action: "setValue", args: ["revise @"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  const search = await screen.findByRole("combobox", { name: "Buscar referências" });
  await waitFor(() => expect(index).toHaveBeenCalledWith("p1"));
  fireEvent.change(search, { target: { value: "board" } });
  const list = await screen.findByRole("listbox");
  await waitFor(() =>
    expect(within(list).getAllByRole("option").map((o) => o.textContent)).toEqual(["src/lib/board.ts", "src/components/Board.tsx"]),
  );
  fireEvent.click(within(list).getByRole("option", { name: "src/lib/board.ts" }));
  await waitFor(() => expect(field.value).toBe("revise @src/lib/board.ts "));
  // O foco volta ao campo num requestAnimationFrame; abrir o seletor antes disso o fecharia (CI lento).
  await waitFor(() => expect(document.activeElement).toBe(field));

  // Pelo botão, insere no fim (onde estava o cursor).
  fireEvent.click(dialog.getByRole("button", { name: "Inserir referência" }));
  fireEvent.click(await screen.findByRole("option", { name: "README.md" }));
  await waitFor(() => expect(field.value).toContain("@README.md"));

  await waitFor(() => expect(document.activeElement).toBe(field));
  await waitFor(() => expect(screen.queryByRole("combobox", { name: "Buscar referências" })).toBeNull());
  field.setSelectionRange(7, 7);
  fireEvent.click(dialog.getByRole("button", { name: "Inserir referência" }));
  const folders = await screen.findByRole("combobox", { name: "Buscar referências" });
  fireEvent.change(folders, { target: { value: "lib/" } });
  await screen.findByRole("option", { name: "Pasta src/lib/" });
  fireEvent.keyDown(folders, { key: "Enter" });
  await waitFor(() => expect(field.value).toBe("revise @src/lib/ @src/lib/board.ts @README.md "));
  await waitFor(() => expect(document.activeElement).toBe(field));
  await waitFor(() => expect(field.selectionStart).toBe("revise @src/lib/ ".length));

  // A pasta app/src/utils/ também casa com "api" por subsequência.
  await waitFor(() => expect(screen.queryByRole("combobox", { name: "Buscar referências" })).toBeNull());
  field.setSelectionRange(0, 0);
  fireEvent.click(dialog.getByRole("button", { name: "Inserir referência" }));
  const references = await screen.findByRole("combobox", { name: "Buscar referências" });
  fireEvent.change(references, { target: { value: "api" } });
  await screen.findByRole("option", { name: "Pasta app/src/utils/" });
  fireEvent.keyDown(references, { key: "Enter" });
  await waitFor(() => expect(field.value).toMatch(/^@app\/src\/api\.ts revise /));
});
