import { expect, test } from "vitest";
import { askedQuestion, openQuestions, optionAnswer, questionText, questionsForUser } from "./asked-question";

test("lê a pergunta, as opções em ordem, a recomendada e o resto", () => {
  const asked = askedQuestion("Pergunta: Manter a coluna antiga?\nA) Manter por uma versão (recomendada)\nB) Remover agora\n\nClientes 1.x ainda leem.");
  expect(asked).toEqual({
    question: "Manter a coluna antiga?",
    options: [
      { letter: "A", label: "Manter por uma versão", recommended: true },
      { letter: "B", label: "Remover agora", recommended: false },
    ],
    details: "Clientes 1.x ainda leem.",
  });
  expect(optionAnswer(asked!.options[0]!)).toBe("A) Manter por uma versão");
});

test("aceita o Markdown que os modelos põem em volta", () => {
  const asked = askedQuestion("**Question:** Which `port`?\n\n- **A)** 8080\n- **B)** 9090 (recommended)\n");
  expect(asked!.question).toBe("Which port?");
  expect(asked!.options.map((o) => [o.letter, o.label, o.recommended])).toEqual([["A", "8080", false], ["B", "9090", true]]);
});

test("a recomendação com condição vale, e a condição fica no texto da opção", () => {
  const asked = askedQuestion("Pergunta: qual cor?\nA) Azul (recomendada, se for o uso principal)\nB) Verde");
  expect(asked!.options[0]).toEqual({ letter: "A", label: "Azul (se for o uso principal)", recommended: true });
});

test("a pergunta depois do que já foi feito vale quando traz as opções", () => {
  const asked = askedQuestion("Criei a lista.\n\nPergunta: qual cor?\n\n- A) Azul\n- B) Verde\n\nDepois crio o arquivo.");
  expect(asked).toMatchObject({ question: "Qual cor?", details: "Depois crio o arquivo." });
  expect(asked!.options.map((o) => o.label)).toEqual(["Azul", "Verde"]);
  expect(askedQuestion("Criei a lista.\n\nPergunta: qual cor?")).toBeNull();
});

test("sem duas opções em ordem, fica a pergunta para responder escrevendo", () => {
  expect(askedQuestion("Pergunta: qual porta usar?\n\nA API antiga usa 8080.")).toEqual({ question: "Qual porta usar?", options: [], details: "A API antiga usa 8080." });
  expect(askedQuestion("Pergunta: e agora?\nA) só esta")!.options).toEqual([]);
  expect(askedQuestion("Pergunta: e agora?\nB) fora de ordem\nC) idem")!.options).toEqual([]);
});

test("texto comum não é pergunta, e a da subtarefa não é do usuário", () => {
  expect(askedQuestion("Pronto. Pergunta: nenhuma")).toBeNull();
  expect(askedQuestion(null)).toBeNull();
  const summary = "Pergunta: x?\nA) um\nB) dois";
  expect(questionsForUser({ asking: true, parent_id: null, summary })[0]!.asked.options).toHaveLength(2);
  expect(questionsForUser({ asking: true, parent_id: "pai", summary })).toEqual([]);
  expect(questionsForUser({ asking: false, parent_id: null, summary })).toEqual([]);
});

test("as registradas vêm antes da do fim do turno, e as fechadas e as de tarefa cancelada não contam", () => {
  const question = { text: "Qual porta?", options: ["8080", "9090"], recommended: "B", reason: "livre", context: "A API antiga usa 8080.", state: "open" as const, created_at: "" };
  const task = { asking: true, parent_id: null, summary: "Pergunta: e o nome?", questions: [{ ...question, number: 1, state: "answered" as const }, { ...question, number: 2 }] };
  const all = questionsForUser(task);
  expect(all.map((q) => q.number)).toEqual([2, null]);
  expect(all[0]!.asked).toEqual({
    question: "Qual porta?", details: "A API antiga usa 8080.",
    options: [{ letter: "A", label: "8080", recommended: false }, { letter: "B", label: "9090", recommended: true }],
  });
  expect(all[0]!.reason).toBe("livre");
  expect(questionText(task)).toBe("Qual porta?");
  expect(openQuestions({ ...task, status: "cancelled" })).toEqual([]);
});

test("a resposta final que repete a ignorada neste turno não a traz de volta", () => {
  const question = { text: "Qual porta?", options: [], created_at: "" };
  const ignored = { ...question, number: 1, state: "ignored" as const, ignored_at: "2027-01-01T10:05:00Z" };
  const other = { ...question, number: 2, text: "E o nome?", state: "open" as const };
  const all = (started_at: string) => questionsForUser({ asking: true, started_at, summary: "Pergunta: qual porta?", questions: [ignored, other] }).map((q) => q.number);
  expect(all("2027-01-01T10:00:00Z")).toEqual([2]);
  // Num turno seguinte ela é uma pergunta nova.
  expect(all("2027-01-01T11:00:00Z")).toEqual([2, null]);
});

test("uma pergunta repetida no fim preserva o número e as opções da registrada", () => {
  const question = { number: 1, text: "Qual porta?", options: ["8080", "9090"], state: "open" as const, created_at: "" };
  const all = (summary: string) => questionsForUser({ asking: true, summary, questions: [question] }).map((q) => q.number);
  expect(all("**Pergunta:** qual   porta? Escolha a porta local.")).toEqual([1]);
  expect(all("Pergunta: qual porta?\nA) 8080\nB) 9090")).toEqual([1]);
  expect(all("Pergunta: qual porta?\nA) 8080\nB) 7070")).toEqual([1, null]);
  expect(all("Pergunta: Qual porta? E qual servidor?")).toEqual([1, null]);
  expect(all("Pergunta: Qual porta externa?")).toEqual([1, null]);
});
