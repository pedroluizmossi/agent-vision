import { expect, test } from "vitest";
import { SECTIONS, readDetailLayout } from "./detail-layout";

test("um layout salvo antes dos servidores MCP os põe depois de Ferramentas, ocultos se elas estavam", () => {
  const old = ["notes", "tools", "environment", "usage", "changes", "servers", "tree", "background"];
  expect(readDetailLayout({ order: old, hidden: ["tools"], expanded: {} })).toMatchObject({
    order: ["notes", "tools", "mcp", "environment", "links", "usage", "changes", "servers", "tree", "subagents", "background"],
    hidden: ["tools", "mcp"],
  });
  expect(readDetailLayout({ order: old, hidden: [], expanded: {} }).hidden).toEqual([]);
});

test("um layout salvo antes dos Subagentes os oculta junto com a árvore de delegação", () => {
  const order = SECTIONS.filter((id) => id !== "subagents");
  // O Essencial como era gravado antes da seção existir.
  const essential = readDetailLayout({ order, hidden: order.filter((id) => id !== "environment" && id !== "links" && id !== "usage"), expanded: {} });
  expect(essential.order.filter((id) => !essential.hidden.includes(id))).toEqual(["environment", "links", "usage"]);
  expect(readDetailLayout({ order, hidden: [], expanded: {} }).hidden).toEqual([]);
  // Quem já escolheu mostrar só os Subagentes mantém a escolha.
  expect(readDetailLayout({ order: [...SECTIONS], hidden: ["tree"], expanded: {} }).hidden).toEqual(["tree"]);
});

test("um layout salvo antes dos PRs e issues os põe embaixo do ambiente, ocultos se ele estava", () => {
  const order = SECTIONS.filter((id) => id !== "links");
  expect(readDetailLayout({ order, hidden: [], expanded: {} })).toMatchObject({ order: [...SECTIONS], hidden: [] });
  expect(readDetailLayout({ order, hidden: ["environment"], expanded: {} }).hidden).toEqual(["environment", "links"]);
});

test("quem já tem os servidores MCP no layout mantém a escolha, e sem layout vale a ordem padrão", () => {
  const order = ["mcp", ...SECTIONS.filter((id) => id !== "mcp")];
  expect(readDetailLayout({ order, hidden: ["tools"], expanded: {} })).toMatchObject({ order, hidden: ["tools"] });
  expect(readDetailLayout(null).order).toEqual([...SECTIONS]);
});

test("um layout salvo com o nome antigo da seção de PRs e issues mantém o lugar, o oculto e o aberto", () => {
  const order = ["notes", "github", "environment", ...SECTIONS.filter((id) => !["notes", "links", "environment"].includes(id))];
  expect(readDetailLayout({ order, hidden: ["github", "tree"], expanded: { github: false, usage: true } })).toEqual({
    order: order.map((id) => id === "github" ? "links" : id), hidden: ["links", "tree"], expanded: { links: false, usage: true },
  });
  // Visível no layout antigo continua visível, mesmo com o ambiente oculto.
  expect(readDetailLayout({ order, hidden: ["environment"], expanded: {} }).hidden).toEqual(["environment"]);
});
