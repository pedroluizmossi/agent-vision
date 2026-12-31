// A orientação escrita para um plano sobrevive a sair da tela, como o texto das outras caixas de mensagem.
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterContextProvider, createMemoryHistory } from "@tanstack/react-router";
import type { ReactNode } from "react";
import { beforeEach, expect, test, vi } from "vitest";
import { api, type PlanState } from "@/api";
import { PlanInspector } from "@/components/orchestration/PlanInspector";
import { PlanPanel } from "@/components/PlanPanel";
import i18n from "@/lib/i18n";
import { createAppRouter } from "@/router";

const plan = {
  version: "4", next: "work", decisions: [], spent: 0, unknown: false, required: false, verifying: false, verified: false, proof: null,
  policy: { paused: false, check: null },
  lead: { id: "w-lead", project_id: "p1", kind: "feature", status: "in_progress", title: "Plano", criteria: [], evidence: [], dependencies: [], description: "", revision: 1 },
  items: [], tasks: [], log: [], history: [],
} as unknown as PlanState;

const views: [string, ReactNode][] = [
  ["no painel da conversa", <PlanPanel key="p" id="t-lead" />],
  ["no inspetor da central", <PlanInspector key="i" planId="t-lead" plan={plan} selectedId="__lead__" onSelect={() => {}} />],
];

beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
  vi.restoreAllMocks();
  vi.spyOn(api, "planState").mockResolvedValue(plan);
  vi.spyOn(api, "orchestrationProfiles").mockResolvedValue([]);
});

function show(view: ReactNode) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  return render(
    <QueryClientProvider client={client}><RouterContextProvider router={router}>{view}</RouterContextProvider></QueryClientProvider>,
  );
}

async function field() {
  if (!screen.queryByRole("textbox")) fireEvent.click(await screen.findByRole("button", { name: "Acompanhar" }));
  return screen.findByRole<HTMLInputElement>("textbox");
}

test.each(views)("a orientação não se perde ao sair da tela %s", async (_, view) => {
  show(view);
  fireEvent.input(await field(), { target: { value: "troque o banco" } });
  cleanup();
  show(view);
  expect((await field()).value).toBe("troque o banco");
});

test.each(views)("a orientação enviada não volta ao campo quando a resposta chega com a tela fora %s", async (_, view) => {
  let answer!: (state: PlanState) => void;
  vi.spyOn(api, "planCommand").mockImplementation(() => new Promise((resolve) => { answer = resolve; }));
  show(view);
  fireEvent.input(await field(), { target: { value: "troque o banco" } });
  fireEvent.click(screen.getByRole("button", { name: "Redirecionar" }));
  await waitFor(() => expect(api.planCommand).toHaveBeenCalled());
  cleanup();
  answer(plan);
  await new Promise((resolve) => setTimeout(resolve, 20));
  show(view);
  expect((await field()).value).toBe("");
});

test("a resposta escrita para uma pergunta do plano não aparece na pergunta seguinte", async () => {
  const asking = (question: string) => ({ ...plan, next: "decision", decisions: ["decision"], tasks: [{ id: "t-lead", asking: true, question }] }) as unknown as PlanState;
  const view = (state: PlanState) => <PlanInspector planId="t-lead" plan={state} selectedId="__lead__" onSelect={() => {}} />;
  show(view(asking("Qual porta?")));
  const reply = () => screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Resposta à pergunta" });
  fireEvent.input(await reply(), { target: { value: "a 8080" } });
  cleanup();
  show(view(asking("Qual porta?")));
  expect((await reply()).value).toBe("a 8080");
  cleanup();
  show(view(asking("Qual banco?")));
  expect((await reply()).value).toBe("");
});
