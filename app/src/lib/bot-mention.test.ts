import { expect, test } from "vitest";
import { botMention, insertBotMention } from "./bot-mention";

const bots = [
  { id: "1", name: "Revisor" },
  { id: "2", name: "Revisor PR" },
  { id: "3", name: "Docs" },
];

test("a mensagem que começa com @bot vira pedido àquele bot", () => {
  expect(botMention("@Revisor revise o diff", bots)).toEqual({ bot: bots[0], prompt: "revise o diff" });
  expect(botMention("  @docs\nconfira o README  ", bots)).toEqual({ bot: bots[2], prompt: "confira o README" });
  expect(botMention("@Docs", bots)).toEqual({ bot: bots[2], prompt: "" });
});

test("o nome mais longo ganha e o nome precisa terminar ali", () => {
  expect(botMention("@Revisor PR olhe o #12", bots)?.bot).toBe(bots[1]);
  expect(botMention("@Revisores olhe", bots)).toBeNull();
  expect(botMention("@src/main.rs veja", bots)).toBeNull();
});

test("a menção no meio do texto não é pedido ao bot", () => {
  expect(botMention("peça ao @Revisor", bots)).toBeNull();
  expect(botMention("sem menção", bots)).toBeNull();
});

test("escolher o bot põe a menção no começo e troca a que havia", () => {
  expect(insertBotMention("revise @", bots[0], bots, 7)).toEqual({ text: "@Revisor revise ", caret: 16 });
  expect(insertBotMention("@Docs confira", bots[0], bots, null).text).toBe("@Revisor confira");
  expect(insertBotMention("", bots[2], bots, null).text).toBe("@Docs ");
});
