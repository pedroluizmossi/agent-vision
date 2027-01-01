import { expect, test } from "vitest";
import { normalizeVoice, voiceContext } from "./text";

const place = { words: "", files: [] };

test("a grafia do projeto tem prioridade e não altera trechos de outras palavras", () => {
  expect(normalizeVoice("Abra cargo toml e voice input tsx no git hub", { words: "git hub = GitHub Enterprise", files: ["app/Voice.Input.tsx"] }, false))
    .toBe("Abra Cargo.toml e Voice.Input.tsx no GitHub Enterprise");
  expect(normalizeVoice("mygithub e C++", { ...place, words: "c++ = C Plus Plus" }, false)).toBe("mygithub e C Plus Plus");
});

test("só o primeiro sinal de igual separa o que se fala da grafia", () => {
  expect(normalizeVoice("rode com dry run", { ...place, words: "dry run = --dry-run=client" }, false)).toBe("rode com --dry-run=client");
});

test("o nome do projeto e o da branch voltam à grafia deles", () => {
  const here = { ...place, project: "agent-vision", branch: "feat/ditado-tinyasr-local" };
  expect(normalizeVoice("No agent vision, olhe a feat ditado tinyasr local.", here, false)).toBe("No agent-vision, olhe a feat/ditado-tinyasr-local.");
});

test("um nome que é uma palavra comum não troca a frase", () => {
  expect(normalizeVoice("Abra uma nova tela no app", { ...place, project: "App", branch: "nova-tela" }, false)).toBe("Abra uma nova tela no app");
});

test("o reconhecedor recebe o projeto, a branch e o vocabulário como se fala", () => {
  const context = voiceContext({ words: "cê lê i = CLI\nHyprland", project: "agent-vision", branch: "fix/login-do-agent" });
  expect(context).toMatchObject({ project: "agent vision", branch: "fix login do agent" });
  expect(context.words).toMatch(/^cê lê i, Hyprland, /);
});

test("só remove hesitações e palavras repetidas quando solicitado", () => {
  expect(normalizeVoice("Hmm, teste teste isto", place, true)).toBe("teste isto");
  expect(normalizeVoice("Hmm, teste teste isto", place, false)).toBe("Hmm, teste teste isto");
});

test("a limpeza entende acentos: não corta palavra parecida e tira a repetida", () => {
  expect(normalizeVoice("ele está estável agora", place, true)).toBe("ele está estável agora");
  expect(normalizeVoice("você você vai", place, true)).toBe("você vai");
  expect(normalizeVoice("água água fria", place, true)).toBe("água fria");
});
