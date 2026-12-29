import { fireEvent, render, screen, within } from "@testing-library/react";
import { expect, test } from "vitest";
import { Transcript } from "@/components/Transcript";
import i18n from "@/lib/i18n";
import { createTranscript } from "@/lib/transcript";

const ts = "2026-12-01T00:00:00Z";

test("o trabalho do subagente fica no bloco que o abriu, e a saída cortada e a parada aparecem", async () => {
  await i18n.changeLanguage("pt-BR");
  const messages = createTranscript().update([
    { seq: 1, ts, type: "user_message", text: "oi" },
    { seq: 2, ts, type: "tool_call", id: "a", name: "Agent", input: { description: "Ler a.txt", prompt: "leia" } },
    { seq: 3, ts, type: "tool_call", id: "b", name: "Read", input: { file_path: "a.txt" }, parent: "a" },
    { seq: 4, ts, type: "tool_result", id: "b", output: "x", is_error: false, parent: "a", full_chars: 20_000 },
    { seq: 5, ts, type: "tool_result", id: "a", output: "ok", is_error: false },
    { seq: 6, ts, type: "result", text: null, is_error: true, cost_usd: null, duration_ms: null, stop: "max_turns" },
  ] as never);
  render(<Transcript messages={messages} running={false} />);
  const block = screen.getByText(/Ler a\.txt/).closest("div")!;
  const read = within(block).getByRole("button", { name: /Read/ });
  expect(screen.getAllByRole("button", { name: /Read/ })).toHaveLength(1);
  fireEvent.click(read);
  expect(await within(block).findByText("Saída cortada: tinha 20.000 caracteres.")).toBeTruthy();
  expect(screen.getByText("Limite de passos atingido.")).toBeTruthy();
});

test("o turno que parou no limite de uso diz isso, e não que a CLI deu erro", async () => {
  await i18n.changeLanguage("pt-BR");
  const messages = createTranscript().update([
    { seq: 1, ts, type: "user_message", text: "oi" },
    { seq: 2, ts, type: "result", text: "You've hit your 5-hour limit", is_error: true, cost_usd: null, duration_ms: null, stop: "rate_limit" },
  ] as never);
  render(<Transcript messages={messages} running={false} />);
  expect(screen.getByText("Limite de uso atingido.")).toBeTruthy();
  expect(screen.queryByText("Erro na CLI.")).toBeNull();
});
