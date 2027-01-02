import { expect, test } from "vitest";
import { sessionMarkdown } from "@/lib/session-markdown";
import { sessionDefaults } from "@/test/fixtures";

const origins = { user: "Você", agent: "Agent", workflow: "Workflow", automation: "Automação", plugin: "Plugin", system: "agent-vision", unknown: "Não se sabe" };

test("sessão vira Markdown com falas, ferramentas e saídas", () => {
  const md = sessionMarkdown(
    { ...sessionDefaults, id: "s1", agent: "claude_code", title: "Ajustar CSS", cwd: "/p", updated_at_ms: 0, archived: false },
    [
      { type: "user_message", text: "ajuste o botão", ts: null },
      { type: "tool_call", id: "c1", name: "Read", input: { path: "a.css" }, ts: null },
      { type: "tool_result", id: "c1", output: "x ``` y", is_error: false, ts: null },
      { type: "message", text: "Feito.", ts: null },
    ],
    { you: "Você", origins, attached: "Foi junto", untitled: "Sem título", tool: "Ferramenta", output: "Saída", session: "Conversa", folder: "Diretório" },
  );
  expect(md).toContain("# Ajustar CSS\n\n- **Agent:** Claude Code\n- **Conversa:** `s1`\n- **Diretório:** `/p`");
  expect(md).toContain("## Você\n\najuste o botão");
  expect(md).toContain("**Ferramenta `Read`**");
  expect(md).toContain("````\nx ``` y\n````");
  expect(md.match(/## Claude Code/g)).toHaveLength(1);
  expect(md.trimEnd().endsWith("Feito.")).toBe(true);
});

test("a exportação diz quem pediu, a pergunta respondida e o que foi junto", () => {
  const md = sessionMarkdown(
    { ...sessionDefaults, id: "s1", agent: "codex", title: "t", cwd: null, updated_at_ms: 0, archived: false },
    [
      { type: "user_message", text: "Sim", ts: null, parts: [{ type: "answer", number: 1, question: "Pode?" }, { type: "reference", kind: "item", label: "#7 Login", text: "corpo", url: "https://x.y/7" }] },
      { type: "user_message", text: "rode", ts: null, origin: "automation" },
    ],
    { you: "Você", origins, attached: "Foi junto", untitled: "Sem título", tool: "Ferramenta", output: "Saída", session: "Conversa", folder: "Diretório" },
  );
  expect(md).toContain("## Você\n\n> Pode?\n\nSim\n\nFoi junto:\n\n- #7 Login (https://x.y/7)");
  expect(md).toContain("## Automação\n\nrode");
  expect(md).not.toContain("corpo");
});
