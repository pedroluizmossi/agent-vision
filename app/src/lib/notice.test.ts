import { beforeAll, expect, test } from "vitest";
import type { Task } from "@/api";
import { applyLanguage } from "./i18n";
import { askedNow, endingText, noticeSnippet } from "./notice";
import { hideSecrets } from "./secrets";

beforeAll(() => applyLanguage("pt-BR"));

test("o texto do aviso sai sem Markdown, código, tabela nem painel", () => {
  expect(noticeSnippet("## Pronto\n\nApaguei **oito** itens de `build/` e _nenhum_ falhou.\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\n```sh\nrm -rf build\n```\n- veja o [relatório](https://x.dev/r)"))
    .toBe("Apaguei oito itens de build/ e nenhum falhou. veja o relatório");
  expect(noticeSnippet("Feito.\n\n```spec\n{\"op\":\"add\",\"path\":\"/root\",\"value\":\"a\"}\n```")).toBe("Feito.");
  expect(noticeSnippet("## Só o título")).toBe("Só o título");
  // Nome de arquivo e conta não são ênfase.
  expect(noticeSnippet("Mudei snake_case_name e 2 * 3 * 4.")).toBe("Mudei snake_case_name e 2 * 3 * 4.");
});

test("nenhum comentário HTML sobra no aviso, nem o que se recompõe ou não fecha", () => {
  expect(noticeSnippet("Feito. <!-- nota\ninterna --> Falta testar.")).toBe("Feito. Falta testar.");
  expect(noticeSnippet("Feito.<!<!-- x -->-- y --> Falta testar.")).toBe("Feito. Falta testar.");
  expect(noticeSnippet("Feito. <!-- sem fim")).toBe("Feito.");
  expect(noticeSnippet("Feito. <!<!-- x -->-- sem fim")).toBe("Feito.");
  expect(noticeSnippet("Feito.<!--> Falta testar.")).toBe("Feito. Falta testar.");
  // Tirar o Markdown também pode recompor um.
  expect(noticeSnippet("Feito. <!~~-- y --> fim")).toBe("Feito. fim");
  // O do bloco de código sai com o bloco, sem levar o resto do texto.
  expect(noticeSnippet("Feito.\n\n```html\n<!-- sem fim\n```\n\nFalta testar.")).toBe("Feito. Falta testar.");
  expect(noticeSnippet("De a --> b, com x <! y.")).toBe("De a --> b, com x <! y.");
});

test("um texto enorme cheio de comentários não trava a tela", () => {
  const started = performance.now();
  for (const piece of ["<!--", "<!", "<!<!-- x -->--"]) noticeSnippet(piece.repeat(200_000));
  expect(performance.now() - started).toBeLessThan(5_000);
});

test("o texto comprido para numa palavra, com reticências", () => {
  const text = noticeSnippet("palavra ".repeat(80));
  expect(text.length).toBeLessThanOrEqual(220);
  expect(text).toMatch(/palavra…$/);
});

test("credencial não aparece no aviso, e texto comum fica", () => {
  const secrets = ["ghp_0123456789abcdefghijABCDEFGHIJ", "hunter2hunter", "s3nh4forte", "abcdefghijklmnopqrstu"];
  const text = noticeSnippet(`Use ${secrets[0]}, password=${secrets[1]} em postgres://app:${secrets[2]}@db/x com Authorization: Bearer ${secrets[3]}`);
  for (const secret of secrets) expect(text).not.toContain(secret);
  expect(hideSecrets("O token expirou, e a senha: obrigatória continua. Pasta task-force.")).toBe("O token expirou, e a senha: obrigatória continua. Pasta task-force.");
});

const task = (patch: object) => ({ id: "t", prompt: "Arrumar o login", status: "completed", ...patch }) as unknown as Task;

test("o fim conta a resposta, a falha conta a causa, e o pedido só entra sem nada melhor", () => {
  expect(endingText(task({ summary: "O login **voltou**." }))).toBe("O login voltou.");
  expect(endingText(task({ status: "failed", failure: "rate_limit", summary: "429" }))).toMatch(/^Limite de uso atingido\. /);
  expect(endingText(task({ status: "failed", summary: "erro 12 da CLI" }))).toBe("erro 12 da CLI");
  expect(endingText(task({ summary: null }))).toBe("Arrumar o login");
});

test("a pergunta à vista é a mais nova das avisadas, ou a que o usuário está respondendo", () => {
  const question = (number: number) => ({ number, text: `P${number}?`, options: [], state: "open" });
  const asking = task({ questions: [question(1), question(2), question(3)] });
  expect(askedNow(asking, [1, 2])).toMatchObject({ question: { number: 2 }, others: 1 });
  expect(askedNow(asking, [1, 2], 1)).toMatchObject({ question: { number: 1 } });
  expect(askedNow(asking, [9])).toBeNull();
});
