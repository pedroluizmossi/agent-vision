/**
 * Mensagens de outros agents dentro do texto de uma mensagem do usuário, como as CLIs gravam:
 * `<teammate-message teammate_id="delta" …>texto</teammate-message>` (agent teams do Claude Code),
 * `<cross-session-message from-name="sessao-a" …>texto</cross-session-message>` (SendMessage entre
 * sessões) e o aviso "The coordinator sent a message…" (pai para subagente). Na conversa, elas aparecem
 * como mensagem do agent que mandou, não como se o usuário tivesse escrito.
 */
export type AgentNote =
  | { kind: "message"; from: string; body: string }
  /** O teammate ficou ocioso (`idle_notification`); `summary` é o resumo do que ele fez, quando veio. */
  | { kind: "idle"; from: string; summary: string | null };

const ENVELOPES = [
  { tag: "teammate-message", name: "teammate_id" },
  { tag: "cross-session-message", name: "from-name" },
] as const;

const COORDINATOR = /^The coordinator sent a message[^\n]*\n/;

function attribute(open: string, name: string): string | null {
  const match = open.match(new RegExp(`\\s${name}="([^"]*)"`));
  return match?.[1] || null;
}

function idleSummary(body: string): { from: string | null; summary: string | null } | null {
  if (!body.startsWith("{") || !body.includes("idle_notification")) return null;
  try {
    const note = JSON.parse(body) as { type?: string; from?: string; result?: string; summary?: string };
    if (note.type !== "idle_notification") return null;
    return { from: note.from ?? null, summary: note.result?.trim() || note.summary?.trim() || null };
  } catch {
    return null;
  }
}

/** As mensagens de agents no texto, ou `null` quando o texto é do próprio usuário. */
export function agentNotes(text: string): AgentNote[] | null {
  const coordinator = text.match(COORDINATOR);
  if (coordinator) {
    const body = text.slice(coordinator[0].length).trim();
    return body ? [{ kind: "message", from: "coordinator", body }] : null;
  }
  const notes: AgentNote[] = [];
  for (const { tag, name } of ENVELOPES) {
    const pattern = new RegExp(`<${tag}(\\s[^>]*)?>([\\s\\S]*?)</${tag}>`, "g");
    for (const match of text.matchAll(pattern)) {
      const from = attribute(match[1] ?? "", name) ?? "?";
      const body = match[2].trim();
      const idle = idleSummary(body);
      if (idle) notes.push({ kind: "idle", from: idle.from ?? from, summary: idle.summary });
      else if (body) notes.push({ kind: "message", from, body });
    }
  }
  return notes.length > 0 ? notes : null;
}
