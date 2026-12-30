import { render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, test } from "vitest";
import { Transcript } from "@/components/Transcript";
import i18n from "@/lib/i18n";
import { reviewFormOf } from "@/lib/review-form";
import { createTranscript } from "@/lib/transcript";

const ts = "2026-12-30T00:00:00Z";
const form = (approved: boolean, problem?: string) => ({
  approved, checked: ["Li o diff"], ...(problem && { findings: [{ severity: approved ? "low" : "high", problem, file: "a.rs", line: 3 }] }),
});
const call = (id: string, name: string, input: object, is_error = false) => [
  { type: "tool_call", id, name, input }, { type: "tool_result", id, output: is_error ? "falta `findings`" : "Registrada", is_error },
];

beforeEach(async () => void (await i18n.changeLanguage("pt-BR")));

function show(...events: object[]) {
  const all = [{ type: "user_message", text: "revise" }, ...events];
  const messages = createTranscript().update(all.map((event, i) => ({ seq: i + 1, ts, task_id: "t1", ...event })) as never);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Transcript messages={messages} running={false} taskId="t1" />
    </QueryClientProvider>,
  );
}

test("a conversa do revisor mostra só a última ficha aceita", () => {
  show(
    ...call("c1", "mcp__agent_vision__finish_review", form(false), true),
    ...call("c2", "mcp__agent_vision__finish_review", form(false, "Perde dados")),
    ...call("c3", "mcp__agent_vision__finish_review", form(true, "Nome melhor")),
    { type: "message", text: "Pode seguir." },
  );
  const card = within(screen.getByRole("region", { name: "Resultado da revisão" }));
  expect(card.getByText("Aprovada")).toBeTruthy();
  expect(card.getByText("· 1 sugestão")).toBeTruthy();
  expect(card.getByText("a.rs:3")).toBeTruthy();
  expect(screen.queryByText("Perde dados")).toBeNull();
});

test("lê a ficha como cada CLI a manda e ignora as outras ferramentas", () => {
  const input = form(false, "Perde dados");
  const read = reviewFormOf("mcp__agent_vision__finish_review", input)!;
  expect(read).toEqual({ approved: false, checked: ["Li o diff"], findings: [{ severity: "high", problem: "Perde dados", file: "a.rs", line: 3, fix: null }] });
  // O Oh My Pi chama por `av_call`, e alguns modelos mandam a lista como texto.
  expect(reviewFormOf("av_call", { name: "finish_review", arguments: input })).toEqual(read);
  expect(reviewFormOf("finish_review", { ...input, findings: JSON.stringify(input.findings) })).toEqual(read);
  expect(reviewFormOf("finish_review", { approved: "sim" })).toBeNull();
  expect(reviewFormOf("Bash", { command: "ls" })).toBeNull();
});
