import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { expect, vi } from "vitest";
import { api } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";
import { visibleControl } from "@/test/visible-controls";

// O que os testes das Configurações têm em comum (`settings*.agent.test.tsx`). São vários arquivos, um por assunto,
// para a suíte rodar em paralelo: cada teste monta o app inteiro, e um arquivo só virava o mais lento do CI.

export const agent = createAgent();

export function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  return render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

export function setupDaemon() {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([
    { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" },
  ]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
    { kind: "omp", label: "Oh My Pi", binary: "omp", path: "/bin/omp", available: true },
  ]);
  vi.spyOn(api, "modelLevels").mockResolvedValue({
    light: { agent: "claude_code", model: "haiku", effort: null },
    standard: { agent: "claude_code", model: "sonnet", effort: null },
    strong: { agent: "claude_code", model: "opus", effort: null },
  });
  vi.spyOn(api, "blockedModels").mockResolvedValue({ models: {} });
  vi.spyOn(api, "resourceUsage").mockResolvedValue({ daemon: { rss_bytes: null, cpu_percent: null }, services: {}, sampled_at: "" });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
}

/** Para o `afterEach` de cada arquivo. */
export function resetSettingsTest() {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
}

// Uma ação do agent por preferência, cada uma com o app inteiro na tela: um teste por grupo de abas, para
// nenhum juntar ações demais.
export const option = (ref: string, label: string) => {
  const controls = agent.snapshot().filter(visibleControl);
  const control = controls.find((entry) => entry.label === ref && entry.items?.some((item) => item.label === label));
  expect(control, `${ref}: ${label}`).toBeDefined();
  return { ref: control!.ref, action: "setValue" as const, args: [label] };
};
export const run = async (step: Parameters<typeof agent.act>[0]["steps"][number]) => {
  const result = await agent.act({ steps: [step] });
  expect(result.ok, result.error?.message).toBe(true);
};
export const openTab = (name: string) => fireEvent.click(screen.getByRole("tab", { name }));
export const check = (ref: string, checked: boolean) => run({ ref, action: "setChecked", args: [checked] });

export async function openSettings() {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const app = renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  await run({ ref: "Configurações", action: "press" });
  await screen.findByRole("dialog", { name: "Configurações" });
  return app;
}

export const saved = () => JSON.parse(localStorage.getItem("av.settings")!);
