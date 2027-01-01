// Mudar um campo da revisão pelo desenho não pode reescrever o bloco `review` inteiro: comentários e texto em várias linhas ficam.
import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { StepInspector } from "@/components/workflows/StepInspector";
import i18n from "@/lib/i18n";
import { readWorkflow } from "@/lib/workflow-doc";

beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
});

afterEach(() => {
  vi.restoreAllMocks();
});

const SOURCE = `version: 3
name: propor
steps:
  - id: aplicar
    name: Aplicar
    level: standard
    permission: full
    prompt: Aplique.
    review:
      level: strong # quem confere
      prompt: |
        Rode os testes.
        Leia o diff.
      rounds: 2
`;

function Editor({ onSource }: { onSource: (source: string) => void }) {
  const [source, setSource] = useState(SOURCE);
  const doc = readWorkflow(source);
  return (
    <StepInspector doc={doc} step={doc.steps[0]!} onSelect={() => {}} onReveal={() => {}}
      onEdit={(edit) => {
        const next = edit(source);
        setSource(next);
        onSource(next);
      }} />
  );
}

test("mudar as rodadas da revisão guarda o comentário e o texto em várias linhas", async () => {
  const onSource = vi.fn();
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  render(<QueryClientProvider client={client}><Editor onSource={onSource} /></QueryClientProvider>);
  fireEvent.change(await screen.findByRole("textbox", { name: "Rodadas de correção" }), { target: { value: "3" } });
  expect(onSource).toHaveBeenLastCalledWith(SOURCE.replace("rounds: 2", "rounds: 3"));
});
