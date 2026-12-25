import { expect, test } from "vitest";
import { SECTIONS, readDetailLayout } from "./detail-layout";

test("um layout salvo antes dos servidores MCP os põe depois de Ferramentas, ocultos se elas estavam", () => {
  const old = ["notes", "tools", "environment", "usage", "changes", "servers", "tree", "background"];
  expect(readDetailLayout({ order: old, hidden: ["tools"], expanded: {} })).toMatchObject({
    order: ["notes", "tools", "mcp", "environment", "usage", "changes", "servers", "tree", "subagents", "background"],
    hidden: ["tools", "mcp"],
  });
  expect(readDetailLayout({ order: old, hidden: [], expanded: {} }).hidden).toEqual([]);
});

test("quem já tem os servidores MCP no layout mantém a escolha, e sem layout vale a ordem padrão", () => {
  const order = ["mcp", ...SECTIONS.filter((id) => id !== "mcp")];
  expect(readDetailLayout({ order, hidden: ["tools"], expanded: {} })).toMatchObject({ order, hidden: ["tools"] });
  expect(readDetailLayout(null).order).toEqual([...SECTIONS]);
});
