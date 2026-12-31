/**
 * Mensagens de outros agents dentro do texto de uma mensagem do usuário, como chegam na conversa:
 * `<teammate-message teammate_id="delta" …>` (agent teams do Claude Code), `<cross-session-message
 * from-name="…">` (SendMessage entre sessões), "The coordinator sent a message…" (pai para subagente),
 * `<irc from="parent" agent="Main">` (Oh My Pi) e `<agent-message from="…" kind="…">`, o envelope que o
 * daemon usa para o Codex e para o IRC e os resultados do Oh My Pi. Na conversa, elas aparecem como
 * mensagem do agent que mandou, não como se o usuário tivesse escrito.
 */
export type AgentNote =
  | {
      kind: "message";
      from: string;
      body: string;
      /** Relatório final de um subagente ou worker. */
      report?: boolean;
      /** O texto foi gravado cifrado pela CLI (Codex, do pai para o filho). */
      encrypted?: boolean;
    }
  /** O teammate ficou ocioso (`idle_notification`); `summary` é o resumo do que ele fez, quando veio. */
  | { kind: "idle"; from: string; summary: string | null };

const ENVELOPES = [
  { tag: "agent-message", name: "from" },
  { tag: "teammate-message", name: "teammate_id" },
  { tag: "cross-session-message", name: "from-name" },
  { tag: "irc", name: "agent" },
] as const;

const COORDINATOR = /^The coordinator sent a message[^\n]*\n/;

/** Avisos que as CLIs põem em volta das mensagens de agents. Qualquer outro texto fora dos envelopes é do usuário. */
const WRAPPERS = [/^\[[^\]\n]*\]$/, /^Another Claude session sent a message:?$/, /^This came from another Claude session\.?$/];

const envelopePattern = (tag: string) => new RegExp(`<${tag}(\\s[^>]*)?>([\\s\\S]*?)</${tag}>`, "g");

/** Há texto fora dos envelopes e dos avisos em volta deles: um prompt que só cita as tags. */
function hasOwnText(text: string): boolean {
  const rest = ENVELOPES.reduce((acc, { tag }) => acc.replace(envelopePattern(tag), "\n"), text);
  return rest.split("\n").some((line) => {
    const trimmed = line.trim();
    return trimmed !== "" && !WRAPPERS.some((w) => w.test(trimmed));
  });
}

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

/** Nome curto de um agent: o caminho do Codex (`/root/eco`) vira o último pedaço (`eco`). */
export function agentName(name: string): string {
  return name.startsWith("/") && name.length > 1 ? name.slice(name.lastIndexOf("/") + 1) : name;
}

/** As mensagens de agents no texto, ou `null` quando o texto é do próprio usuário. */
export function agentNotes(text: string): AgentNote[] | null {
  const coordinator = text.match(COORDINATOR);
  if (coordinator) {
    const body = text.slice(coordinator[0].length).trim();
    return body ? [{ kind: "message", from: "coordinator", body }] : null;
  }
  if (hasOwnText(text)) return null;
  const found: { at: number; note: AgentNote }[] = [];
  for (const { tag, name } of ENVELOPES) {
    for (const match of text.matchAll(envelopePattern(tag))) {
      const open = match[1] ?? "";
      const from = agentName(attribute(open, name) ?? attribute(open, "from") ?? "?");
      const body = match[2].trim();
      const encrypted = attribute(open, "encrypted") === "true";
      const idle = idleSummary(body);
      const at = match.index;
      if (idle) found.push({ at, note: { kind: "idle", from: idle.from ?? from, summary: idle.summary } });
      else if (body || encrypted) {
        found.push({ at, note: { kind: "message", from, body, report: attribute(open, "kind") === "report", encrypted } });
      }
    }
  }
  // Envelopes de tipos diferentes no mesmo texto saem na ordem em que chegaram.
  return found.length > 0 ? found.sort((a, b) => a.at - b.at).map(({ note }) => note) : null;
}

/** Ferramenta com que um agent fala com outro ou cria outro, lida dos argumentos de cada CLI. */
export type AgentToolCall =
  | { kind: "send"; to: string; body: string; encrypted: boolean }
  | { kind: "spawn"; names: string[]; agentType: string | null; description: string | null; prompt: string | null; worker: boolean; encrypted: boolean };

const str = (value: unknown) => (typeof value === "string" && value.trim() ? value.trim() : null);
/** O Codex grava cifrado (Fernet, `gAAAA…`) o que o pai manda ao filho. */
const isEncrypted = (text: string | null) => !!text && /^gAAAA[\w-]{20,}/.test(text);

/**
 * Lê uma chamada de ferramenta de comunicação: `SendMessage` e `Agent`/`Task` (Claude Code),
 * `send_message` e `spawn_agent` (Codex), `invoke_subagent` (Antigravity), `vibe_send`, `vibe_spawn`, `task` e `write` em `agent://<nome>`
 * (Oh My Pi). Outras ferramentas devolvem `null`.
 */
export function agentToolCall(name: string, input: unknown): AgentToolCall | null {
  const args = (input && typeof input === "object" ? input : {}) as Record<string, unknown>;
  const send = (to: string | null, body: string | null): AgentToolCall | null =>
    to ? { kind: "send", to: agentName(to), body: isEncrypted(body) ? "" : (body ?? ""), encrypted: isEncrypted(body) } : null;
  switch (name) {
    case "SendMessage":
      return send(str(args.to), str(args.message) ?? str(args.content));
    case "send_message":
      return send(str(args.target), str(args.message));
    case "vibe_send":
      return send(str(args.session), str(args.message));
    case "write": {
      const path = str(args.path);
      return path?.startsWith("agent://") ? send(path.slice("agent://".length), str(args.content)) : null;
    }
    case "Agent":
    case "Task": {
      const teammate = str(args.name);
      return {
        kind: "spawn",
        names: teammate ? [teammate] : [],
        agentType: str(args.subagent_type),
        description: str(args.description),
        prompt: str(args.prompt),
        worker: false,
        encrypted: false,
      };
    }
    case "spawn_agent": {
      const message = str(args.message);
      return {
        kind: "spawn",
        names: [str(args.task_name)].filter((n): n is string => !!n).map(agentName),
        agentType: str(args.agent_type) ?? str(args.role),
        description: null,
        prompt: isEncrypted(message) ? null : message,
        worker: false,
        encrypted: isEncrypted(message),
      };
    }
    case "invoke_subagent":
      return {
        kind: "spawn",
        names: [],
        agentType: str(args.TypeName),
        description: str(args.Role),
        prompt: str(args.Prompt),
        worker: false,
        encrypted: false,
      };
    case "vibe_spawn":
      return { kind: "spawn", names: [str(args.name)].filter((n): n is string => !!n), agentType: str(args.cli), description: null, prompt: str(args.prompt), worker: true, encrypted: false };
    case "task": {
      const tasks = Array.isArray(args.tasks) ? (args.tasks as Record<string, unknown>[]) : [];
      if (tasks.length === 0) return null;
      return {
        kind: "spawn",
        names: tasks.map((t) => str(t.name) ?? str(t.agent) ?? "?"),
        agentType: str(tasks[0].agent),
        description: null,
        prompt: tasks.map((t) => `**${str(t.name) ?? "?"}**: ${str(t.task) ?? ""}`).join("\n\n") || str(args.context),
        worker: false,
        encrypted: false,
      };
    }
    default:
      return null;
  }
}
