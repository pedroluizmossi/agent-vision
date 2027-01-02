import { AGENT_LABEL } from "@/api";
import { partName, readMessage } from "@/lib/message";
import { type Origin, originOf } from "@/lib/origin";
import type { ConversationEvent, LocalSession } from "@/lib/sessions";

const fence = (text: string) => "`".repeat(Math.max(3, ...[...text.matchAll(/`+/g)].map((m) => m[0].length + 1)));

/** Conversa de uma sessão local em Markdown, como a exportação das tarefas. */
export function sessionMarkdown(session: LocalSession, events: ConversationEvent[], labels: { you: string; origins: Record<Origin, string>; attached: string; untitled: string; tool: string; output: string; session: string; folder: string }, tools = true): string {
  const agent = AGENT_LABEL[session.agent];
  const out = [`# ${session.title || labels.untitled}`, "", `- **Agent:** ${agent}`, `- **${labels.session}:** \`${session.id}\``];
  if (session.cwd) out.push(`- **${labels.folder}:** \`${session.cwd}\``);
  out.push("");
  let speaker = "";
  for (const e of events) {
    if (e.type === "user_message") {
      const { text, parts, answer, origin } = readMessage(e);
      const who = originOf(origin);
      out.push(`## ${who === "user" || who === "unknown" ? labels.you : labels.origins[who]}`, "");
      if (answer) out.push(...answer.question.split("\n").map((line) => `> ${line}`), "");
      if (text.trim()) out.push(text.trim(), "");
      // O que outro agent mandou é a mensagem; do resto, basta o nome.
      for (const part of parts) if (part.type === "agent_note") out.push(`**${part.from}**`, "", part.body.trim(), "");
      const attached = parts.filter((part) => part.type !== "agent_note" && part.type !== "answer" && part.type !== "notice")
        .flatMap((part) => (partName(part) ? [`- ${partName(part)}${"url" in part && part.url ? ` (${part.url})` : ""}`] : []));
      if (attached.length) out.push(`${labels.attached}:`, "", ...attached, "");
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
