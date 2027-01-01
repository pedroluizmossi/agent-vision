import { expect, test } from "vitest";
import * as foundation from "@/locales/foundation";
import { daemonNote } from "./daemon-notes";
import { isDaemonText, ownText, returnedText, toldScreen } from "./own-text";
import { splitScreen } from "./screen-line";

const ID = "071f8a51-0526-4c69-a561-4ada08e33202";
/** A linha como o app a escreve, com os textos do idioma. */
const line = (language: "en" | "pt", kind: "page" | "task" | "project", values: Record<string, string>) =>
  foundation[language][`help.screen.${kind}`].replace(/\{\{(\w+)\}\}/g, (_, name: string) => values[name]!);

test.each(["en", "pt"] as const)("os três formatos da tela atual saem do texto (%s)", (language) => {
  const cases = [
    [line(language, "task", { label: "atualizar o site (já)", id: ID }), { kind: "task", label: "atualizar o site (já)", target: ID }],
    [line(language, "project", { label: "pedidos", id: "p1" }), { kind: "project", label: "pedidos", target: "p1" }],
    [line(language, "page", { label: "Ao vivo", path: "/live" }), { kind: "screen", label: "Ao vivo", target: "/live" }],
  ] as const;
  for (const [written, screen] of cases) {
    expect(splitScreen(`manda pra frente\n\n${written}`)).toEqual({ text: "manda pra frente", screen: { ...screen, line: written } });
    // Só com anexo, a mensagem é só a linha.
    expect(splitScreen(written).text).toBe("");
    expect(splitScreen(`\n\n${written}`).text).toBe("");
  }
});

test("um texto parecido que o usuário escreveu fica como está", () => {
  const screen = "[Tela atual: Início (/)]";
  for (const text of [
    `${screen}\n\no que é essa linha?`,
    `por que aparece ${screen}`,
    `veja\n${screen}`,
    `veja\n\n${screen} aqui`,
    "veja\n\n[Tela atual: conversa “x”]",
    "veja\n\n[Tela atual: Início]",
    "veja\n\n[Tela atual: conversation “x”, id 1]",
  ]) expect(splitScreen(text)).toEqual({ text, screen: null });
  // Só a última sai.
  expect(splitScreen(`veja\n\n${screen}\n\n${screen}`).text).toBe(`veja\n\n${screen}`);
});

test("a resposta a uma pergunta se separa da pergunta, com aspas, parênteses e várias linhas", () => {
  const cases = [
    ["Pode?", "A) Sim, como na proposta", "Sim, como na proposta"],
    ['Uso "a" (ou "b")?', "B) b", "b"],
    ['Uso ("x"): y?', "A) x", "x"],
    ["Qual destas?\n\n- (a) uma\n- \"b\"", "a primeira\ne a segunda", "a primeira\ne a segunda"],
    ['Tela de 5" ou 7?', 'a de ("5"): menor', 'a de ("5"): menor'],
    ["Quais?", "A) isto\nB) aquilo", "A) isto\nB) aquilo"],
  ] as const;
  for (const [question, sent, text] of cases) {
    expect(daemonNote(`Resposta à pergunta #4 ("${question}"): ${sent}`)).toEqual({ note: "answer", question, text });
  }
  expect(daemonNote("Resposta à pergunta #4: sim")).toBeNull();
  const ignored = "[agent-vision] O usuário ignorou a pergunta #4: Qual porta?\nA resposta não vem. Siga sem ela e não repita a pergunta.";
  expect(daemonNote(ignored)).toEqual({ note: "ignored", text: "Qual porta?" });
  expect(isDaemonText(ignored)).toBe(true);
  const whole = 'Resposta à pergunta #4 ("Pode?"): A) Sim\n\n[Tela atual: Início (/)]';
  expect(ownText(whole)).toBe("Sim");
  expect(isDaemonText(whole)).toBe(false);
  expect(isDaemonText("[agent-vision] O usuário recusou: Apagar X. Não tente de novo sem ele pedir.")).toBe(true);
});

test("da fila ao campo volta o texto do usuário, com a última tela no fim", () => {
  const live = "[Tela atual: Ao vivo (/live)]";
  expect(returnedText([`um\n\n[Tela atual: Início (/)]`, `dois\n\n${live}`, "três"])).toBe(`um\n\ndois\n\ntrês\n\n${live}`);
  expect(returnedText(["um"])).toBe("um");
  // O começo da resposta fica: sem ele o agent não saberia o que foi respondido.
  expect(returnedText(['Resposta à pergunta #1 ("Pode?"): A) Sim'])).toBe('Resposta à pergunta #1 ("Pode?"): A) Sim');
  expect(toldScreen([`um\n\n${live}`, "dois"])).toBe(live);
  expect(toldScreen(["um"])).toBeNull();
});
