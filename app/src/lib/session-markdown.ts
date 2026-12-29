import { AGENT_LABEL } from "@/api";
import type { ConversationEvent, LocalSession } from "@/lib/sessions";

const fence = (text: string) => "`".repeat(Math.max(3, ...[...text.matchAll(/`+/g)].map((m) => m[0].length + 1)));

/** Conversa de uma sessão local em Markdown, como a exportação das tarefas. */
export function sessionMarkdown(session: LocalSession, events: ConversationEvent[], labels: { you: string; untitled: string; tool: string; output: string; session: string; folder: string }, tools = true): string {
  const agent = AGENT_LABEL[session.agent];
  const out = [`# ${session.title || labels.untitled}`, "", `- **Agent:** ${agent}`, `- **${labels.session}:** \`${session.id}\``];
  if (session.cwd) out.push(`- **${labels.folder}:** \`${session.cwd}\``);
  out.push("");
  let speaker = "";
  for (const e of events) {
    if (e.type === "user_message") {
      out.push(`## ${labels.you}`, "", e.text.trim(), "");
      speaker = "user";
    } else if (e.type === "message") {
      if (speaker !== "agent") out.push(`## ${agent}`, "");
      speaker = "agent";
      out.push(e.text.trim(), "");
    } else if (tools && e.type === "tool_call") {
      if (speaker !== "agent") out.push(`## ${agent}`, "");
      speaker = "agent";
      const input = JSON.stringify(e.input, null, 2);
      const f = fence(input);
      out.push(`**${labels.tool} \`${e.name}\`**`, "", `${f}json`, input, f, "");
    } else if (tools && e.type === "tool_result") {
      const text = e.output.length > 4000 ? `${e.output.slice(0, 4000)}\n…` : e.output;
      const f = fence(text);
      out.push(`<details><summary>${labels.output}</summary>`, "", f, text.trimEnd(), f, "", "</details>", "");
    }
  }
  return out.join("\n").trimEnd() + "\n";
}
