// A edição pendente de um preset: trocar, criar outro ou fechar pergunta antes de descartar; sem mudança, não pergunta.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory, createRootRoute, createRouter } from "@tanstack/react-router";
import { useState } from "react";
import { toast } from "@ui-sdk/react/toast";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Preset } from "@/api";
import { PresetsDialog } from "@/components/PresetsDialog";
import "@/lib/i18n";
import { DEFAULT_SETTINGS } from "@/lib/user-settings";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const reviewer: Preset = {
  id: "rev", name: "Revisor", description: "revisa diffs", agent: "codex", model: null, effort: null, autonomy: "read_only",
  isolated: false, instructions: "Seja direto.", delegates_to: [], created_at: "2026-11-24T00:00:00Z", updated_at: "2026-11-24T00:00:00Z",
};
const builder: Preset = { ...reviewer, id: "imp", name: "Implementador", description: "implementa" };
const ASK = "Descartar a edição?";

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([reviewer, builder]);
  vi.spyOn(api, "presetUsage").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "bots").mockResolvedValue([]);
  vi.spyOn(api, "botSummaries").mockResolvedValue([]);
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const client = () => new QueryClient({ defaultOptions: { queries: { retry: false } } });
const name = () => screen.getByRole<HTMLInputElement>("textbox", { name: "Nome" });
const type = (value: string) => fireEvent.input(name(), { target: { value } });
const answer = async (button: string) => {
  fireEvent.click(within(await screen.findByRole("alertdialog", { name: ASK })).getByRole("button", { name: button }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
};

async function renderScreen(start = "/agents") {
  const router = createAppRouter(createMemoryHistory({ initialEntries: [start] }));
  render(<QueryClientProvider client={client()}><RouterProvider router={router} /></QueryClientProvider>);
  if (start !== "/agents") {
    await screen.findByRole("button", { name: "Novo trabalho" });
    await router.navigate({ to: "/agents" });
  }
  await waitFor(() => expect(name().value).toBe("Revisor"));
  return router;
}

async function renderDialog() {
  const onClose = vi.fn();
  function Host() {
    const [open, setOpen] = useState(true);
    return <PresetsDialog open={open} onOpenChange={(next) => { setOpen(next); if (!next) onClose(); }} defaults={DEFAULT_SETTINGS} />;
  }
  const router = createRouter({ routeTree: createRootRoute({ component: Host }), history: createMemoryHistory() });
  render(<QueryClientProvider client={client()}><RouterProvider router={router as never} /></QueryClientProvider>);
  await waitFor(() => expect(name().value).toBe("Revisor"));
  return onClose;
}

test("trocar de preset com edição pendente pergunta, e continuar editando mantém o texto", async () => {
  await renderScreen();
  type("Revisor novo");
  fireEvent.click(screen.getByRole("option", { name: /Implementador/ }));
  await answer("Continuar editando");
  expect(name().value).toBe("Revisor novo");

  fireEvent.click(screen.getByRole("option", { name: /Implementador/ }));
  await answer("Descartar");
  await waitFor(() => expect(name().value).toBe("Implementador"));
});

test("criar um preset com edição pendente pergunta antes", async () => {
  await renderScreen();
  type("Revisor novo");
  fireEvent.click(screen.getByRole("button", { name: "Novo preset" }));
  await answer("Continuar editando");
  expect(name().value).toBe("Revisor novo");
  fireEvent.click(screen.getByRole("button", { name: "Novo preset" }));
  await answer("Descartar");
  await waitFor(() => expect(name().value).toBe(""));
});

// Sem edição, a cópia abre direto: coberto em `preset-actions.agent.test.tsx`.
test("duplicar com edição pendente cria a cópia e pergunta antes de abri-la", async () => {
  const presets = [reviewer, builder];
  vi.spyOn(api, "presets").mockImplementation(async () => [...presets]);
  const duplicate = vi.spyOn(api, "duplicatePreset").mockImplementation(async () => {
    const n = presets.length - 1;
    const copy: Preset = { ...reviewer, id: `copia-${n}`, name: `Revisor (cópia ${n})` };
    presets.push(copy);
    return copy;
  });
  // O editor assume a ação do host do shell por montar depois dele. No app é sempre assim; aqui, com a tela já carregada
  // por outro teste, abrir direto em `/agents` montaria os dois juntos.
  await renderScreen("/");
  type("Revisor novo");
  fireEvent.click(screen.getByRole("button", { name: "Duplicar" }));
  await answer("Continuar editando");
  expect(duplicate).toHaveBeenCalledExactlyOnceWith("rev");
  expect(await screen.findByRole("option", { name: /Revisor \(cópia 1\)/ })).toBeTruthy();
  expect(screen.getByRole("form", { name: "Preset Revisor" })).toBeTruthy();
  expect(name().value).toBe("Revisor novo");

  fireEvent.click(screen.getByRole("button", { name: "Duplicar" }));
  await answer("Descartar");
  await waitFor(() => expect(name().value).toBe("Revisor (cópia 2)"));
  expect(screen.getByRole("form", { name: "Preset Revisor (cópia 2)" })).toBeTruthy();
});

test("sem edição, ou com ela desfeita, trocar e criar não perguntam", async () => {
  await renderScreen();
  type("Outro");
  type("Revisor");
  // Marcar e desmarcar uma opção também volta ao que era.
  const isolate = screen.getByRole("switch", { name: "Isolar numa worktree" });
  fireEvent.click(isolate);
  fireEvent.click(isolate);
  fireEvent.click(screen.getByRole("option", { name: /Implementador/ }));
  await waitFor(() => expect(name().value).toBe("Implementador"));
  fireEvent.click(screen.getByRole("button", { name: "Novo preset" }));
  await waitFor(() => expect(name().value).toBe(""));
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("depois de salvar não há edição pendente", async () => {
  await renderScreen();
  const update = vi.spyOn(api, "updatePreset").mockImplementation(async (id, input) => ({ ...reviewer, ...input, id }) as Preset);
  const success = vi.spyOn(toast, "success");
  type("Revisor novo");
  fireEvent.click(screen.getByRole("button", { name: "Salvar preset" }));
  await waitFor(() => expect(update).toHaveBeenCalled());
  await waitFor(() => expect(success).toHaveBeenCalledWith("Preset Revisor novo salvo"));
  fireEvent.click(screen.getByRole("option", { name: /Implementador/ }));
  await waitFor(() => expect(name().value).toBe("Implementador"));
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("sair da tela Agents com edição pendente pergunta antes", async () => {
  const router = await renderScreen();
  type("Revisor novo");
  void router.navigate({ to: "/" });
  await answer("Continuar editando");
  expect(router.state.location.pathname).toBe("/agents");
  expect(name().value).toBe("Revisor novo");
  void router.navigate({ to: "/" });
  await answer("Descartar");
  await waitFor(() => expect(router.state.location.pathname).toBe("/"));
});

test("fechar o diálogo de presets só pergunta com edição pendente", async () => {
  const onClose = await renderDialog();
  type("Revisor novo");
  fireEvent.click(screen.getByRole("button", { name: "Fechar" }));
  await answer("Continuar editando");
  expect(onClose).not.toHaveBeenCalled();
  expect(name().value).toBe("Revisor novo");
  fireEvent.click(screen.getByRole("button", { name: "Fechar" }));
  await answer("Descartar");
  await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
});

test("fechar o diálogo de presets sem edição fecha direto", async () => {
  const onClose = await renderDialog();
  fireEvent.click(screen.getByRole("button", { name: "Fechar" }));
  await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("usar agora no diálogo, com edição pendente, pergunta antes de fechar", async () => {
  const onClose = await renderDialog();
  type("Revisor novo");
  fireEvent.click(screen.getByRole("button", { name: "Usar agora" }));
  await answer("Continuar editando");
  expect(onClose).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Usar agora" }));
  await answer("Descartar");
  await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
});

test("depois de apagar um preset, salvar o que delegava para ele não manda o apagado de volta", async () => {
  let saved: Preset[] = [reviewer, { ...builder, delegates_to: ["rev"] }];
  vi.spyOn(api, "presets").mockImplementation(async () => saved);
  // O daemon tira o apagado de quem delegava para ele, e recusa quem o mandar de volta.
  vi.spyOn(api, "deletePreset").mockImplementation(async (id) => {
    saved = saved.filter((p) => p.id !== id).map((p) => ({ ...p, delegates_to: p.delegates_to.filter((d) => d !== id) }));
  });
  const update = vi.spyOn(api, "updatePreset").mockImplementation(async (id, input) => ({ ...builder, ...input, id }));
  await renderScreen("/");
  fireEvent.click(screen.getByRole("button", { name: "Apagar" }));
  await waitFor(() => expect(name().value).toBe("Implementador"));
  type("Implementador sênior");
  fireEvent.click(screen.getByRole("button", { name: "Salvar preset" }));
  await waitFor(() => expect(update).toHaveBeenCalled());
  expect(update.mock.calls[0]![1].delegates_to).toEqual([]);
});

/** A criação fica a caminho até `finish`. */
function slowCreate() {
  const saved = [reviewer, builder];
  vi.spyOn(api, "presets").mockImplementation(async () => [...saved]);
  let finish = () => {};
  const create = vi.spyOn(api, "createPreset").mockImplementation((input) => new Promise((resolve) => {
    finish = () => {
      const preset = { ...reviewer, ...input, id: "novo" } as Preset;
      saved.push(preset);
      resolve(preset);
    };
  }));
  return { create, finish: () => finish() };
}

test("o que se digita enquanto o preset grava não é apagado pela resposta", async () => {
  await renderScreen();
  const slow = slowCreate();
  const update = vi.spyOn(api, "updatePreset").mockImplementation(async (id, input) => ({ ...reviewer, ...input, id }) as Preset);
  fireEvent.click(screen.getByRole("button", { name: "Novo preset" }));
  type("Primeiro");
  fireEvent.click(screen.getByRole("button", { name: "Criar preset" }));
  await waitFor(() => expect(slow.create).toHaveBeenCalledTimes(1));
  type("Primeiro e mais");
  await act(async () => slow.finish());
  await screen.findByRole("form", { name: "Preset Primeiro" });
  expect(name().value).toBe("Primeiro e mais");
  // Já criado: salvar de novo muda o mesmo preset.
  fireEvent.click(screen.getByRole("button", { name: "Salvar preset" }));
  await waitFor(() => expect(update).toHaveBeenCalledWith("novo", expect.objectContaining({ name: "Primeiro e mais" })));
  expect(slow.create).toHaveBeenCalledTimes(1);
});

test("abrir outro preset enquanto o anterior grava não volta para o anterior", async () => {
  await renderScreen();
  const slow = slowCreate();
  fireEvent.click(screen.getByRole("button", { name: "Novo preset" }));
  type("Primeiro");
  fireEvent.click(screen.getByRole("button", { name: "Criar preset" }));
  await waitFor(() => expect(slow.create).toHaveBeenCalledTimes(1));
  fireEvent.click(screen.getByRole("option", { name: /Implementador/ }));
  await answer("Descartar");
  await waitFor(() => expect(name().value).toBe("Implementador"));
  await act(async () => slow.finish());
  await screen.findByRole("option", { name: /Primeiro/ });
  await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
  expect(name().value).toBe("Implementador");
});
