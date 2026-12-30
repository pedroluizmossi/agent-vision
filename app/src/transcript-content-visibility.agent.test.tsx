import { render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { Transcript } from "@/components/Transcript";
import i18n from "@/lib/i18n";
import { createTranscript } from "@/lib/transcript";

const ts = "2026-12-01T00:00:00Z";

afterEach(() => vi.restoreAllMocks());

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

test("a resposta que vira antiga guarda a altura que tinha, para a conversa não encolher e jogar a rolagem para cima", async () => {
  await i18n.changeLanguage("pt-BR");
  const events = [
    { seq: 1, ts, type: "user_message", text: "primeira" },
    { seq: 2, ts, type: "message", text: "resposta comprida" },
    { seq: 3, ts, type: "user_message", text: "segunda" },
  ];
  const messages = (extra: object[] = []) => createTranscript().update([...events, ...extra] as never);
  // A altura só pode ser lida antes de o `content-visibility` valer: depois, o navegador responde a provisória.
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (this: HTMLElement) {
    return this.matches(".av-transcript-item, [data-resting]") ? 120 : 2800;
  });
  const { rerender } = render(<Transcript messages={messages()} running />);
  const answer = () => screen.getByText("resposta comprida").closest("li")!;
  expect("resting" in answer().dataset).toBe(false);
  const before = answer();

  rerender(<Transcript messages={messages([{ seq: 4, ts, type: "message", text: "começou" }])} running />);
  expect(answer()).toBe(before);
  expect("resting" in answer().dataset).toBe(true);
  expect(answer().style.containIntrinsicBlockSize).toBe("auto 2800px");
  // A que já abriu antiga fica com a altura provisória do estilo: medir todas ao abrir seria caro.
  const first = screen.getByText("primeira").closest("li")!;
  expect(first.classList.contains("av-transcript-item")).toBe(true);
  expect(first.style.containIntrinsicBlockSize).toBe("");
});
