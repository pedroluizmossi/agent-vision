// O Enter que confirma uma composição (IME, tecla morta) não envia a orientação do plano pela metade.
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterContextProvider, createMemoryHistory } from "@tanstack/react-router";
import { expect, test, vi } from "vitest";
import { api, type PlanState } from "@/api";
import { PlanInspector } from "@/components/orchestration/PlanInspector";
import i18n from "@/lib/i18n";
import { createAppRouter } from "@/router";

const plan = {
  version: "4", next: "work", decisions: [], spent: 0, unknown: false, required: false, verifying: false, verified: false, proof: null,
  policy: { paused: false, check: null },
  lead: { id: "w-lead", project_id: "p1", kind: "feature", status: "in_progress", title: "Plano", criteria: [], evidence: [], dependencies: [], description: "", revision: 1 },
  items: [], tasks: [], log: [], history: [],
} as unknown as PlanState;

test("Enter durante a composição não envia a orientação", async () => {
  await i18n.changeLanguage("pt-BR");
  const command = vi.spyOn(api, "planCommand").mockResolvedValue(plan);
  vi.spyOn(api, "orchestrationProfiles").mockResolvedValue([]);
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterContextProvider router={createAppRouter(createMemoryHistory())}>
        <PlanInspector planId="t-lead" plan={plan} selectedId="__lead__" onSelect={() => {}} />
      </RouterContextProvider>
    </QueryClientProvider>,
  );
  const field = screen.getByRole<HTMLInputElement>("textbox");
  fireEvent.input(field, { target: { value: "使う" } });
  fireEvent.keyDown(field, { key: "Enter", isComposing: true });
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(command).not.toHaveBeenCalled();
  expect(field.value).toBe("使う");

  fireEvent.keyDown(field, { key: "Enter" });
  await waitFor(() => expect(command).toHaveBeenCalledWith("t-lead", expect.objectContaining({ action: "redirect", value: "使う" })));
});
