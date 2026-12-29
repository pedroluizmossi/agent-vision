import { expect, test } from "vitest";
import { sessionMarkdown } from "@/lib/session-markdown";
import { sessionDefaults } from "@/test/fixtures";

test("sessão vira Markdown com falas, ferramentas e saídas", () => {
  const md = sessionMarkdown(
    { ...sessionDefaults, id: "s1", agent: "claude_code", title: "Ajustar CSS", cwd: "/p", updated_at_ms: 0, archived: false },
    [
      { type: "user_message", text: "ajuste o botão", ts: null },
      { type: "tool_call", id: "c1", name: "Read", input: { path: "a.css" }, ts: null },
      { type: "tool_result", id: "c1", output: "x ``` y", is_error: false, ts: null },
      { type: "message", text: "Feito.", ts: null },
    ],
    { you: "Você", untitled: "Sem título", tool: "Ferramenta", output: "Saída", session: "Conversa", folder: "Diretório" },
  );
  expect(md).toContain("# Ajustar CSS\n\n- **Agent:** Claude Code\n- **Conversa:** `s1`\n- **Diretório:** `/p`");
  expect(md).toContain("## Você\n\najuste o botão");
  expect(md).toContain("**Ferramenta `Read`**");
  expect(md).toContain("````\nx ``` y\n````");
  expect(md.match(/## Claude Code/g)).toHaveLength(1);
  expect(md.trimEnd().endsWith("Feito.")).toBe(true);
});
