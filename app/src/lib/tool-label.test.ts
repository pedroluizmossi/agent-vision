import { expect, test } from "vitest";
import { toolDetail, toolLabel } from "./tool-label";

test("o nome de uma ferramenta de servidor MCP vira texto, em qualquer CLI", () => {
  expect(toolLabel("mcp__agent_vision__excalidraw__add_elements")).toBe("Excalidraw: add elements");
  expect(toolLabel("agent_vision.excalidraw__add_elements")).toBe("Excalidraw: add elements");
  expect(toolLabel("av_call", { name: "browser__open_page" })).toBe("Browser: open page");
  expect(toolLabel("mcp__agent_vision__update_plan")).toBe("agent-vision: update plan");
  expect(toolLabel("mcp__meu-servidor__create_issue")).toBe("Meu servidor: create issue");
  expect(toolLabel("github.create_issue")).toBe("Github: create issue");
  for (const own of ["Bash", "Read", "file_change", "exec_command"]) expect(toolLabel(own)).toBe(own);
});

test("o detalhe não mostra o JSON da entrada", () => {
  expect(toolDetail({ command: "cargo test" })).toBe("cargo test");
  expect(toolDetail({ board: "b1", elements: [{ x: 1 }] })).toBe("");
  // Um comando que começa com um colchete continua aparecendo.
  expect(toolDetail({ command: "[ -f a ] && cat a" })).toBe("[ -f a ] && cat a");
});
