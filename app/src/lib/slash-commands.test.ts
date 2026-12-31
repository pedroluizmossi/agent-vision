import type { UIMessage } from "@tanstack/ai";
import { expect, test } from "vitest";
import { commandsOf, groupCommands, rankCommands, recentCommands, rememberCommand, typedSlash, withCommand } from "./slash-commands";

test("a lista é a do turno mais recente que a trouxe", () => {
  const messages = [
    { id: "a1", role: "assistant", parts: [], metadata: { commands: ["compact"], commandDetails: [{ name: "compact", skill: false, description: "Resume" }] } },
    { id: "u1", role: "user", parts: [] },
    { id: "a2", role: "assistant", parts: [], metadata: { commands: ["compact", "code-review"] } },
    { id: "a3", role: "assistant", parts: [], metadata: {} },
  ] as unknown as UIMessage[];
  // A descrição vem uma vez por processo, num turno anterior.
  expect(commandsOf(messages)).toEqual([{ name: "compact", skill: false, description: "Resume" }, { name: "code-review", skill: false }]);
  expect(commandsOf([])).toEqual([]);
});

test("a barra só abre o menu com o campo vazio", () => {
  expect(typedSlash("", "/")).toBe(true);
  expect(typedSlash("veja", "veja/")).toBe(false);
  expect(typedSlash("", "a")).toBe(false);
});

test("a busca põe os que começam com o texto antes dos que só o contêm", () => {
  const all = ["review", "code-review", "compact", "context"].map((name) => ({ name, skill: false }));
  const names = (query: string) => rankCommands(all, query).map((c) => c.name);
  expect(names("/co")).toEqual(["code-review", "compact", "context"]);
  expect(names("rev")).toEqual(["review", "code-review"]);
  expect(names("")).toEqual(["review", "code-review", "compact", "context"]);
});

test("a busca só olha a descrição quando nenhum nome casa: o Enter não troca a skill por um comando que a cita", () => {
  const all = [{ name: "pr-comments", skill: false, description: "Mostra o status do deploy e faz a revisão" }, { name: "deploy", skill: true }, { name: "compact", skill: false }];
  expect(groupCommands(all, [], "deploy")).toMatchObject({ commands: [], skills: [{ name: "deploy" }] });
  expect(rankCommands(all, "revisao").map((c) => c.name)).toEqual(["pr-comments"]);
  expect(rankCommands(all, "resumir", (c) => (c.name === "compact" ? "Resumir a conversa" : "")).map((c) => c.name)).toEqual(["compact"]);
});

test("os recentes desta CLI abrem o menu e somem na busca, sem repetir nem cortar a lista", () => {
  const all = Array.from({ length: 70 }, (_, i) => ({ name: `c${i}`, skill: i >= 10 }));
  for (const name of ["c1", "c2", "sumiu", "c30", "c1"]) rememberCommand("codex", name);
  expect(recentCommands("codex")).toEqual(["c1", "c30", "sumiu", "c2"]);
  expect(recentCommands("omp")).toEqual([]);
  const open = groupCommands(all, recentCommands("codex"), "");
  expect(open.recent.map((c) => c.name)).toEqual(["c1", "c30", "c2"]);
  expect([open.commands.length, open.skills.length]).toEqual([8, 59]);
  expect(groupCommands(all, recentCommands("codex"), "/c30")).toMatchObject({ recent: [], commands: [], skills: [{ name: "c30" }] });
  localStorage.clear();
});

test("escolher o comando troca a barra digitada e mantém o resto", () => {
  expect(withCommand("/", "compact")).toBe("/compact ");
  expect(withCommand("/rev o login", "code-review")).toBe("/code-review o login");
  expect(withCommand("o login", "code-review")).toBe("/code-review o login");
  expect(withCommand("/ o login", "code-review")).toBe("/code-review o login");
});

test("o caminho no começo do texto não é comando: escolher um não o apaga", () => {
  expect(withCommand("/home/ana/app explica", "code-review")).toBe("/code-review /home/ana/app explica");
});
