import { afterEach, expect, test } from "vitest";
import type { UIMessage } from "@tanstack/ai";
import type { MessagePart } from "@/bindings/core";
import { commandsPart } from "@/test/fixtures";
import { addParts, excess, fits, readDraftParts } from "./draft-parts";
import i18n from "./i18n";
import { citedNames, fromUser, lastScreen, messageLang, messageSummary, portable, readMessage, returnable, sameParts } from "./message";
import { originOf, readOrigin } from "./origin";

const issue: MessagePart = { type: "reference", target: { kind: "work_item", provider: "github", id: "7" }, kind: "item", label: "#7 Login", text: "Estado: open", url: "https://x.y/7" };
const screen = (label: string): MessagePart => ({ type: "screen", kind: "screen", label, target: "/live", line: `[${label}]` });
const answer: MessagePart = { type: "answer", number: 1, question: "Pode?" };
const notice: MessagePart = { type: "notice", kind: "denied", subject: "Apagar" };

afterEach(async () => void (await i18n.changeLanguage("pt-BR")));

test("o evento e a mensagem do transcript leem igual", () => {
  const parts = [issue, commandsPart("ls", "pwd"), screen("Início"), answer];
  const event = { text: "faz", parts, origin: "user" as const };
  const message = { id: "u-1", role: "user", parts: [{ type: "text", content: "faz" }], metadata: { sent: parts, origin: "user" } } as UIMessage;
  for (const read of [readMessage(event), readMessage(message)]) {
    expect(read).toMatchObject({ text: "faz", origin: "user", references: [issue], answer, screen: screen("Início") });
    // Cada comando é um cartão; a tela e a pergunta não são.
    expect(read.cards).toEqual([issue, commandsPart("ls"), commandsPart("pwd")]);
  }
});

test("o texto do usuário nunca é recortado", () => {
  const text = 'Resposta à pergunta #1 ("x"): y\n\n<command-results>\n[]\n</command-results>\n\n[Tela atual: Início (/)]';
  expect(readMessage({ text })).toMatchObject({ text, parts: [], cards: [], references: [], notes: [] });
  expect(messageSummary({ text })).toBe(text);
});

test("sem texto, o resumo são os nomes do que foi junto; num aviso, o assunto", () => {
  expect(messageSummary({ text: " ", parts: [issue, commandsPart("ls")] })).toBe("#7 Login, ls");
  expect(messageSummary({ text: "aviso inteiro", parts: [notice] })).toBe("Apagar");
  expect(citedNames([issue, commandsPart("ls")])).toBe("#7 Login https://x.y/7");
});

test("é do usuário o que ele escreveu e o que não diz de quem é", () => {
  const is = (said: Parameters<typeof readMessage>[0]) => fromUser(readMessage(said));
  expect(is({ text: "a" })).toBe(true);
  expect(is({ text: "a", origin: "user" })).toBe(true);
  expect(is({ text: "a", origin: "automation" })).toBe(false);
  expect(is({ text: "a", parts: [notice] })).toBe(false);
  expect(is({ text: "", parts: [{ type: "agent_note", from: "/root/eco", body: "oi" }] })).toBe(false);
});

test("volta ao campo o que pode ser mandado de novo; para outra conversa, só referências e plugins", () => {
  const context: MessagePart = { type: "context", title: "Arquivo", text: "x".repeat(9_000) };
  const back = returnable([{ ...issue, shortened: 9_000 } as MessagePart, context, notice, answer]);
  expect(back[0]).toEqual(issue);
  expect(back[1]).toMatchObject({ type: "reference", kind: "other", label: "Arquivo" });
  expect((back[1] as { text: string }).text).toHaveLength(8_000);
  expect(back.slice(2)).toEqual([answer]);
  expect(portable([issue, screen("a"), answer])).toEqual([issue]);
  expect(sameParts([issue], [{ ...issue, shortened: 1 } as MessagePart])).toBe(true);
  expect(lastScreen([{ text: "", parts: [screen("a")] }, { text: "", parts: [screen("b")] }, { text: "c" }])).toEqual(screen("b"));
});

test("o campo não repete o que já tem e guarda uma tela só", () => {
  const items = addParts(addParts([], [issue, screen("a")]), [{ ...issue, text: "outro" } as MessagePart, screen("b")]);
  expect(items.map((item) => item.kind === "part" && item.part)).toEqual([issue, screen("b")]);
  // O que foi escolhido no @ já cita o mesmo item.
  const pick = { kind: "pick" as const, option: { ref: { kind: "work_item" as const, provider: "github", id: "7" }, label: "#7" } };
  expect(addParts([pick], [issue])).toEqual([pick]);
  expect(readDraftParts(JSON.parse(JSON.stringify([pick, ...items, "lixo", { kind: "x" }])))).toEqual([pick, ...items]);
  expect(readDraftParts("lixo")).toEqual([]);
});

const many = (n: number, type: "reference" | "plugin") => Array.from({ length: n }, (_, i): MessagePart => (type === "reference"
  ? { type, kind: "item", label: `#${i}`, text: `${i}`, target: { kind: "pull", number: i } } : { type, plugin: "todo", name: "T", title: `${i}`, text: `${i}` }));

test("nada some do campo por passar do limite, e dá para saber quantos sobram", () => {
  const items = addParts([], [...many(7, "reference"), ...many(6, "plugin")]);
  expect(items).toHaveLength(13);
  expect(excess(items)).toEqual({ references: 2, plugins: 1 });
  const full = addParts([], many(5, "reference"));
  expect(excess(full)).toEqual({ references: 0, plugins: 0 });
  expect(fits(full, many(6, "reference")[5]!)).toBe(false);
  // O que já está no campo não ocupa outro lugar.
  expect(fits(full, many(1, "reference")[0]!)).toBe(true);
  expect(fits(full, many(1, "plugin")[0]!)).toBe(true);
});

test("a parte que esta versão não conhece tem nome e cartão, e não volta ao campo", () => {
  const unknown: MessagePart = { type: "unknown" };
  expect(messageSummary({ text: "", parts: [unknown] })).toBe("Conteúdo que esta versão não conhece");
  expect(messageSummary({ text: "", parts: [{ type: "conversation", text: "oi" }] })).toBe("Contexto da conversa");
  expect(messageSummary({ text: "", parts: [answer] })).toBe("Pode?");
  expect(readMessage({ text: "", parts: [unknown] }).cards).toEqual([unknown]);
  expect(returnable([unknown])).toEqual([]);
});

test("o idioma da introdução vai só em inglês, e a origem desconhecida conta como não sabida", async () => {
  expect(messageLang()).toBeUndefined();
  await i18n.changeLanguage("en");
  expect(messageLang()).toBe("en");
  expect([originOf(undefined), originOf("other"), originOf("plugin")]).toEqual(["unknown", "unknown", "plugin"]);
  expect([readOrigin("agent"), readOrigin("unknown"), readOrigin("lixo"), readOrigin(3)]).toEqual(["agent", "unknown", undefined, undefined]);
});
