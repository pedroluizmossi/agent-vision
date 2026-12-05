import { expect, test } from "vitest";
import { answerOf, questionsOf } from "./questions";

test("lê as perguntas do AskUserQuestion e descarta o que não dá para mostrar", () => {
  const input = {
    questions: [
      { question: "Chá ou café?", header: "Bebida", options: [{ label: "Chá", description: "quente" }, { label: "Café" }, { label: "" }], multiSelect: false },
      { question: "Chá ou café?", options: [] },
      { question: "", options: [{ label: "x" }] },
      { question: "Quais seções?", options: [{ label: "Intro" }, { label: "Fim" }], multiSelect: true },
    ],
  };
  expect(questionsOf(input)).toEqual([
    { question: "Chá ou café?", header: "Bebida", options: [{ label: "Chá", description: "quente" }, { label: "Café" }], multiSelect: false },
    { question: "Quais seções?", options: [{ label: "Intro" }, { label: "Fim" }], multiSelect: true },
  ]);
  expect(questionsOf({ questions: [] })).toBeNull();
  expect(questionsOf(null)).toBeNull();
  expect(questionsOf({ command: "ls" })).toBeNull();
});

test("a resposta junta as opções marcadas na ordem delas e o texto escrito", () => {
  const q = { question: "Quais seções?", options: [{ label: "Intro" }, { label: "Meio" }, { label: "Fim" }], multiSelect: true };
  expect(answerOf(q, ["Fim", "Intro"], "")).toBe("Intro, Fim");
  expect(answerOf(q, ["Meio"], "  e um apêndice ")).toBe("Meio, e um apêndice");
  expect(answerOf(q, [], "   ")).toBe("");
});
