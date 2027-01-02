import { expect, test } from "vitest";
import { en, pt } from "@/locales/projects";
import { requestSummary } from "./command-results";
import { CONTEXT_INTROS, readReference, splitContext } from "./context-data";
import { ownText, returnedText } from "./own-text";

const ISSUE = "Item 319 de GitHub: Painel: separar os serviços\nEstado: open\nEndereço: https://github.com/a/b/issues/319\n\nDescrição:\n## Problema\n\nTexto";
const sent = (text: string, intro: string, ...items: string[]) => `${text}\n\n${intro}\n${JSON.stringify(items.map((text) => ({ text })))}`;

test.each([en["context.data"], pt["context.data"]])("as referências saem do texto que o app monta: %s", (intro) => {
  expect(CONTEXT_INTROS).toContain(intro);
  const message = sent("faz a issue", intro, ISSUE, "Git (estado local)\nBranch: main");
  expect(splitContext(message)).toEqual({ text: "faz a issue", references: [ISSUE, "Git (estado local)\nBranch: main"] });
  // Com a tela atual no fim, como no Assistente.
  const whole = `${message}\n\n[Tela atual: Ao vivo (/live)]`;
  expect(ownText(whole)).toBe("faz a issue");
  expect(requestSummary(whole)).toBe("faz a issue");
  expect(requestSummary(sent("", intro, ISSUE))).toBe("#319 Painel: separar os serviços");
  // De volta ao campo, o reenvio não pode perder o que o agent recebeu.
  expect(returnedText([message])).toBe(message);
});

test("um JSON que o usuário escreveu fica como está", () => {
  const intro = CONTEXT_INTROS[1]!;
  for (const text of [
    'veja\n\n[{"text":"a"}]',
    `veja ${intro}\n[{"text":"a"}]`,
    `${intro}\n[{"text":1}]`,
    `${intro}\n[{"text":"a"`,
    `${intro}\n[{"text":"a"}]\n\ne isto?`,
  ]) expect(splitContext(text)).toEqual({ text, references: [] });
});

test("cada tipo de referência ganha o nome curto", () => {
  expect(readReference(ISSUE)).toEqual({
    kind: "item", label: "#319 Painel: separar os serviços", url: "https://github.com/a/b/issues/319",
    head: "Estado: open\nEndereço: https://github.com/a/b/issues/319", body: "Descrição:\n## Problema\n\nTexto",
  });
  expect(readReference("User Story AB-7 de Jira: Login\nEndereço: https://x.y/AB-7")).toMatchObject({ kind: "item", label: "AB-7 Login", body: "" });
  expect(readReference("Pull request 12: Login\nEstado: open")).toMatchObject({ kind: "pull", label: "#12 Login" });
  expect(readReference("Chat 649b45c8: oi\nEstado: completed\n\nPedido:\noi")).toMatchObject({ kind: "chat", label: "oi" });
  expect(readReference("Git (estado local)\nBranch: main")).toMatchObject({ kind: "git", label: "", body: "Branch: main" });
  expect(readReference("app · src/a.ts\nconst a = 1;\n\nb")).toMatchObject({ kind: "other", label: "app · src/a.ts", body: "const a = 1;\n\nb" });
});
