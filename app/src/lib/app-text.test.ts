import { expect, test } from "vitest";
import { en, pt } from "@/locales/task";
import { openingOf, PLAN_OPENINGS, splitAppText, splitData } from "./app-text";
import { daemonNote } from "./daemon-notes";
import { CONTEXT_INTROS } from "./context-data";
import { profileInstruction } from "./orchestration";
import { ownText } from "./own-text";

const profile = { id: "fast", name: "Rápido", isolated: true, per_task: [], on_finish: [], max_parallel: 2 } as unknown as Parameters<typeof profileInstruction>[0];

test.each([en, pt])("as regras do planejamento saem do objetivo, com e sem perfil e referências", (texts) => {
  const rules = [texts["orch.template"], texts["orch.contract"]];
  expect(PLAN_OPENINGS.some((line) => texts["orch.template"].startsWith(line))).toBe(true);
  expect(splitAppText(["melhore a tela", "em duas partes", ...rules].join("\n\n"))).toEqual({
    text: "melhore a tela\n\nem duas partes", references: [], conversation: null, plan: { profile: null, text: rules.join("\n\n") },
  });
  const whole = [["melhore a tela", profileInstruction(profile), ...rules].join("\n\n"), `${CONTEXT_INTROS[1]}\n[{"text":"Git (x)"}]`].join("\n\n");
  expect(splitAppText(whole)).toMatchObject({ text: "melhore a tela", references: ["Git (x)"], plan: { profile: "Rápido" } });
  expect(ownText(whole)).toBe("melhore a tela");
});

test("citar as frases no meio do pedido não corta nada", () => {
  for (const text of [`o que faz "${PLAN_OPENINGS[1]}"?`, 'Perfil de orquestração escolhido: "Rápido" (id: fast). o que é isto?', "a\n\n---\n\nContexto: b"]) {
    expect(splitAppText(text)).toEqual({ text, references: [], plan: null, conversation: null });
  }
});

test("a conversa que acompanha o pedido a um bot sai dele", () => {
  const text = "faz a revisão\n\n---\n\nContexto da conversa que fez o pedido (as últimas mensagens, como referência; o pedido é o que vem acima):\n\n**Usuário:** oi";
  expect(splitAppText(text)).toMatchObject({ text: "faz a revisão", conversation: "**Usuário:** oi" });
});

test("quem abriu a tarefa: outro agent, um workflow ou, na dúvida, o usuário", () => {
  const task = { prompt: "faça", parent_id: "p", meta: {} };
  expect(openingOf(task, "faça")).toEqual({ kind: "agent", parent: "p" });
  expect(openingOf(task, "outra mensagem")).toBeNull();
  expect(openingOf({ ...task, parent_id: null }, "faça")).toBeNull();
  for (const key of ["bot.id", "assistant.asked", "assistant.role"]) expect(openingOf({ ...task, meta: { [key]: "x" } }, "faça")).toBeNull();
  expect(openingOf({ ...task, meta: { "assistant.from": "x" } }, "faça")).toEqual({ kind: "agent", parent: "p" });
  const meta = { "workflow-run.id": "r", "workflow-run.name": "Caçar bugs", "workflow-run.step": "corrigir" };
  expect(openingOf({ prompt: "faça", parent_id: null, meta }, "faça")).toEqual({ kind: "workflow", run: "r", name: "Caçar bugs", step: "corrigir", review: false });
});

test("os dados de um passo ficam à parte, menos um valor curto", () => {
  expect(splitData('Valide o PR #<data>446</data> agora.\n\n<data>[{"id":"b1"}]</data>\n\nSó isso.')).toEqual([
    { data: false, text: "Valide o PR #446 agora.\n\n" }, { data: true, text: '[{"id":"b1"}]' }, { data: false, text: "\n\nSó isso." },
  ]);
  expect(splitData("sem <data>fim")).toEqual([{ data: false, text: "sem <data>fim" }]);
});

test("as retomadas e os outros avisos do daemon não são do usuário", () => {
  const note = (text: string) => { const found = daemonNote(text); return found && [found.note, found.text]; };
  expect(note(pt["resume.message"])).toEqual(["resumed", "A execução anterior foi interrompida"]);
  expect(note(en["resume.message"])).toEqual(["resumed", "The previous run was interrupted"]);
  expect(note("[agent-vision] O limite de uso do plano renovou. Continue de onde parou.")).toEqual(["resumed", "O limite de uso do plano renovou"]);
  expect(note("[agent-vision] O usuário aprovou o plano desta conversa. A sua sessão deixou de ser só leitura.\n\nCoordene")).toEqual(["approved", "o plano desta conversa"]);
  expect(note("[Aviso do agent-vision, não é uma mensagem do usuário]\nRetome a coordenação de abc. Dependências aceitas.")).toEqual(["notice", "Retome a coordenação de abc"]);
  expect(note("[agent-vision] Uma frase nova")).toEqual(["notice", "Uma frase nova"]);
  expect(note(`${pt["resume.message"]} E rode os testes.`)).toBeNull();
  expect(note("o [agent-vision] caiu")).toBeNull();
});
