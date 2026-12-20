import { render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { Transcript } from "@/components/Transcript";
import i18n from "@/lib/i18n";
import { createTranscript } from "@/lib/transcript";

const ts = "2026-12-01T00:00:00Z";

test("aplica content-visibility só nas mensagens antigas, poupando a última e a resposta mais recente", async () => {
  await i18n.changeLanguage("pt-BR");
  const messages = createTranscript().update([
    { seq: 1, ts, type: "user_message", text: "primeira" },
    { seq: 2, ts, type: "message", text: "resposta antiga" },
    { seq: 3, ts, type: "user_message", text: "segunda" },
    { seq: 4, ts, type: "message", text: "resposta recente" },
    { seq: 5, ts, type: "user_message", text: "fila" },
  ] as never);
  render(<Transcript messages={messages} running />);
  const items = screen.getByRole("list").querySelectorAll(":scope > li");
  // 5 mensagens + linha de status "iniciando" após a última mensagem do usuário.
  expect(items).toHaveLength(6);
  expect(items[0]?.classList.contains("av-transcript-item")).toBe(true);
  expect(items[1]?.classList.contains("av-transcript-item")).toBe(true);
  expect(items[2]?.classList.contains("av-transcript-item")).toBe(true);
  // Resposta mais recente, última mensagem (enfileirada) e status ficam fora do content-visibility.
  expect(items[3]?.classList.contains("av-transcript-item")).toBe(false);
  expect(items[4]?.classList.contains("av-transcript-item")).toBe(false);
  expect(items[5]?.classList.contains("av-transcript-item")).toBe(false);
});
