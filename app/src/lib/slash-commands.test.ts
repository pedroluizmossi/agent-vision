import type { UIMessage } from "@tanstack/ai";
import { expect, test } from "vitest";
import { commandsOf, rankCommands, typedSlash, withCommand } from "./slash-commands";

test("a lista é a do turno mais recente que a trouxe", () => {
  const messages = [
    { id: "a1", role: "assistant", parts: [], metadata: { commands: ["compact"] } },
    { id: "u1", role: "user", parts: [] },
    { id: "a2", role: "assistant", parts: [], metadata: { commands: ["compact", "code-review"] } },
    { id: "a3", role: "assistant", parts: [], metadata: {} },
  ] as unknown as UIMessage[];
  expect(commandsOf(messages)).toEqual(["compact", "code-review"]);
  expect(commandsOf([])).toEqual([]);
});

test("a barra só abre o menu com o campo vazio", () => {
  expect(typedSlash("", "/")).toBe(true);
  expect(typedSlash("veja", "veja/")).toBe(false);
  expect(typedSlash("", "a")).toBe(false);
});

test("a busca põe os que começam com o texto antes dos que só o contêm", () => {
  const all = ["review", "code-review", "compact", "context"];
  expect(rankCommands(all, "/co")).toEqual(["code-review", "compact", "context"]);
  expect(rankCommands(all, "rev")).toEqual(["review", "code-review"]);
  expect(rankCommands(all, "")).toEqual(all);
});

test("escolher o comando troca a barra digitada e mantém o resto", () => {
  expect(withCommand("/", "compact")).toBe("/compact ");
  expect(withCommand("/rev o login", "code-review")).toBe("/code-review o login");
  expect(withCommand("o login", "code-review")).toBe("/code-review o login");
});
