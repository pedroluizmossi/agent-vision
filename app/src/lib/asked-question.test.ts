import { expect, test } from "vitest";
import { askedQuestion, optionAnswer, questionForUser } from "./asked-question";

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

test("sem duas opções em ordem, fica a pergunta para responder escrevendo", () => {
  expect(askedQuestion("Pergunta: qual porta usar?\n\nA API antiga usa 8080.")).toEqual({ question: "Qual porta usar?", options: [], details: "A API antiga usa 8080." });
  expect(askedQuestion("Pergunta: e agora?\nA) só esta")!.options).toEqual([]);
  expect(askedQuestion("Pergunta: e agora?\nB) fora de ordem\nC) idem")!.options).toEqual([]);
});

test("texto comum não é pergunta, e a da subtarefa não é do usuário", () => {
  expect(askedQuestion("Pronto. Pergunta: nenhuma")).toBeNull();
  expect(askedQuestion(null)).toBeNull();
  const summary = "Pergunta: x?\nA) um\nB) dois";
  expect(questionForUser({ asking: true, parent_id: null, summary })!.options).toHaveLength(2);
  expect(questionForUser({ asking: true, parent_id: "pai", summary })).toBeNull();
  expect(questionForUser({ asking: false, parent_id: null, summary })).toBeNull();
});
