// A escolha de CLI, conta, modelo e esforço no novo chat, e a mudança dos padrões do navegador para o daemon (ADR 0065).
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type AccountInfo, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { loadUserSettings, saveUserSettings } from "@/lib/user-settings";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";
import { runChoice } from "@/test/run-choice";

const agent = createAgent();
const ACCOUNTS: AccountInfo[] = [{ name: "claude" }, { name: "claude-work", label: "work" }];

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function openChat(accounts = ACCOUNTS) {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "parkoon", path: "/dev/parkoon", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true, accounts },
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
  ]);
  const chat = { ...taskDefaults, id: "chat-1", agent: "claude_code", prompt: "oi", cwd: "/dev/parkoon", status: "running", chat: true } as Task;
  vi.spyOn(api, "task").mockResolvedValue(chat);
  vi.spyOn(api, "events").mockResolvedValue([]);
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/chat"] }))} /></QueryClientProvider>);
  return submit;
}

async function send(text = "oi") {
  const field = await screen.findByPlaceholderText("Pergunte algo sobre o projeto…");
  fireEvent.input(field, { target: { value: text } });
  const button = screen.getByRole("button", { name: "Enviar" });
  await waitFor(() => expect(button).toHaveProperty("disabled", false));
  fireEvent.click(button);
}

test("o novo chat mostra a conta que o daemon usaria e manda só a que foi escolhida", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const submit = openChat();
  vi.mocked(api.runChoice).mockResolvedValue(runChoice({ account: "claude-work", chosen_by: { account: "project" } }));
  const picker = await screen.findByRole("combobox", { name: "Conta do Claude Code" });
  await waitFor(() => expect(picker.textContent).toBe("work"));
  expect(picker.getAttribute("title")).toBe("Dos padrões deste projeto ou do espaço.");
  const picked = await agent.act({ steps: [{ ref: "Conta do Claude Code", action: "setValue", args: ["claude"] }] });
  expect(picked.ok, picked.error?.message).toBe(true);
  await send();
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(submit.mock.calls[0]![0]).toMatchObject({ agent: "claude_code", account: "claude", chat: true });
});

test("o novo chat deixa com o daemon o que ninguém escolheu", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const submit = openChat();
  await screen.findByRole("combobox", { name: "Conta do Claude Code" });
  await send();
  await waitFor(() => expect(submit).toHaveBeenCalled());
  for (const key of ["account", "model", "effort"]) expect(submit.mock.calls[0]![0]).not.toHaveProperty(key);
});

test("com uma conta só, o novo chat não mostra o seletor", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  openChat([{ name: "claude" }]);
  await screen.findByRole("combobox", { name: "Quem responde" });
  expect(screen.queryByRole("combobox", { name: "Conta do Claude Code" })).toBeNull();
});

test("com uma conta só e um padrão apontando para conta removida, o seletor aparece e deixa corrigir", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const submit = openChat([{ name: "claude" }]);
  vi.mocked(api.runChoice).mockResolvedValue(runChoice({ account: "claude-work", chosen_by: { account: "project" } }));
  const picker = await screen.findByRole("combobox", { name: "Conta do Claude Code" });
  await waitFor(() => expect(picker.textContent).toContain("claude-work"));
  const picked = await agent.act({ steps: [{ ref: "Conta do Claude Code", action: "setValue", args: ["claude"] }] });
  expect(picked.ok, picked.error?.message).toBe(true);
  await send();
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(submit.mock.calls[0]![0]).toMatchObject({ agent: "claude_code", account: "claude", chat: true });
});

test("os padrões que o navegador guardava vão para o daemon uma vez e saem dali", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", agent: "codex", defaultModels: { codex: "gpt" }, claudeAccount: "claude-work" }));
  openChat();
  await waitFor(() => expect(api.saveRunDefaults).toHaveBeenCalledWith({ agent: "codex", models: { codex: "gpt" }, account: "claude-work" }, true));
  await waitFor(() => expect(JSON.parse(localStorage.getItem("av.settings")!)).toEqual({ language: "pt-BR" }));
  expect((await screen.findByRole("combobox", { name: "Quem responde" })).textContent).toBe("Codex");
});

test("os padrões que já estão no daemon vencem os que sobraram no navegador", async () => {
  await api.saveRunDefaults({ agent: "claude_code", models: {}, account: "claude-work" });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", agent: "codex" }));
  openChat();
  await waitFor(() => expect(JSON.parse(localStorage.getItem("av.settings")!)).toEqual({ language: "pt-BR" }));
  expect(api.saveRunDefaults).toHaveBeenCalledTimes(1);
  expect((await screen.findByRole("combobox", { name: "Quem responde" })).textContent).toBe("Claude Code");
});

test("gravar outra preferência não perde os padrões ainda não levados", () => {
  localStorage.setItem("av.settings", JSON.stringify({ agent: "codex" }));
  saveUserSettings({ ...loadUserSettings(), taskTimeout: "60" });
  expect(JSON.parse(localStorage.getItem("av.settings")!)).toMatchObject({ agent: "codex", taskTimeout: "60" });
  localStorage.clear();
  saveUserSettings(loadUserSettings());
  expect(JSON.parse(localStorage.getItem("av.settings")!)).not.toHaveProperty("agent");
});
