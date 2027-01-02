import type { PanelRefusal } from "./agent-panel";
import { fromUser, readMessage, returnable, type PastPrompt } from "./message";
import type { MessagePart, UIMessage } from "@tanstack/ai";
import type {
  CommandDetail,
  Attachment,
  DeliveryItem,
  DeliveryNote,
  WatchItem,
  EventKind,
  PermissionBy,
  PermissionSuggestion,
  StopReason,
  Task,
  TaskEvent,
  TaskPartial,
  ToolImage,
  TurnNote,
  PlanItem,
} from "@/api";
import type { ContentSize, MessageAuthor, MessageOrigin, MessagePart as SentPart, ToolPatch } from "@/bindings/core";

/** Um pedido de permissão de ferramenta (ADR 0028): aberto enquanto não tem `decision`. */
export interface PermissionEntry {
  requestId: string;
  tool: string;
  input: unknown;
  suggestions: PermissionSuggestion[];
  /** A chamada da ferramenta no log, quando a CLI informa: o cartão fica no lugar dela. */
  toolUseId?: string;
  description?: string;
  ts: string;
  /** Quantas partes a mensagem tinha quando o pedido chegou: onde ele aparece se não houver chamada para ele. */
  at: number;
  decision?: { allow: boolean; by: PermissionBy; message?: string; suggestion?: number; answers?: Record<string, string>; ts: string };
}

/** Aviso do daemon no meio da conversa (`notice`), na posição em que chegou. */
export interface NoticeLine {
  seq: number;
  ts: string;
  text: string;
  at: number;
}

export interface TurnOutcome {
  isError: boolean;
  costUsd: number | null;
  durationMs: number | null;
  /** Por que parou antes de acabar, quando a CLI disse. */
  stop?: StopReason;
}

export type TechnicalLine = { seq: number; ts: string } & (
  | { kind: "stderr" | "raw" | "error"; text: string }
  | { kind: "session"; sessionId: string; model: string | null }
);

export interface TurnMetadata {
  outcome?: TurnOutcome;
  errors: string[];
  technical: TechnicalLine[];
  startedAt: string;
  /** A hora do resultado do turno. */
  endedAt?: string;
  /** A hora do último evento: o fim do turno que não trouxe resultado (interrompido, ou sessão local). */
  lastAt?: string;
  /** Havia algo em segundo plano no fim do turno: ainda rodando, ou já acabado sem abrir outro turno. */
  background?: "running" | "ended";
  /** O trabalho foi cancelado ou falhou depois do resultado do turno. */
  interrupted?: true;
  /** Número do turno na conversa: cada pedido ou entrega abre um. */
  number: number;
}

/** O que a conversa guarda além das partes: o turno (resposta), os anexos (pedido) e o pedaço sendo escrito. */
export interface TranscriptMetadata {
  turn?: TurnMetadata;
  attachments?: Attachment[];
  /** O que foi com a mensagem além do texto. Quem lê é `readMessage`. */
  sent?: SentPart[];
  /** Quem pediu. Ausente: não se sabe. */
  origin?: MessageOrigin;
  /** O plugin que pediu. */
  plugin?: string;
  /** A tarefa que delegou esta mandou a mensagem no meio do turno (ADR 0094). */
  from?: string;
  /** O assistente ou o bot que a escreveu: `role` segue `user`, porque é um pedido ao agent, mas não é do usuário (ADR 0114). */
  author?: MessageAuthor;
  /** A mensagem veio da tarefa aberta no terminal, não da conversa do app. */
  terminal?: boolean;
  /** Primeira mensagem depois de a conversa trocar de lugar: a tela põe um divisor antes dela. */
  section?: "terminal" | "app";
  /** As entregas de subtarefas que abriram este turno (o daemon, não o usuário). */
  deliveries?: DeliveryItem[];
  /** Os avisos e achados das subtarefas que vieram junto. */
  deliveryNotes?: DeliveryNote[];
  /** O que a conversa acompanhava e aconteceu: foi o daemon que abriu este turno (ADR 0079). */
  watched?: WatchItem[];
  /** Chamadas feitas por subagentes: a chamada → a que abriu o subagente. */
  parents?: Record<string, string>;
  /** O script que fez cada chamada (Code Mode do Claude Code). */
  scripts?: Record<string, string>;
  /** O que cada script faz, nas palavras do agent. */
  scriptTitles?: Record<string, string>;
  /** O diff de cada escrita sobre um arquivo que já existia. */
  patches?: Record<string, ToolPatch>;
  /** Quando cada chamada começou e acabou (horários dos eventos). */
  spans?: Record<string, { start: string; end?: string }>;
  /** Tamanho original do arquivo que a chamada escreveu, quando a retenção encurtou o conteúdo. */
  fullContent?: Record<string, ContentSize>;
  /** Tamanho original das saídas cortadas, pela chamada. */
  fullChars?: Record<string, number>;
  /** Imagens que as ferramentas devolveram, pela chamada (o arquivo fica na pasta de anexos da tarefa). */
  toolImages?: Record<string, ToolImage[]>;
  /** Resposta parcial do agent, mostrada no fim da mensagem até a completa chegar. */
  streaming?: { thinking: boolean; text: string };
  /** O turno foi aberto pela própria CLI (um comando em segundo plano terminou), não por uma mensagem. */
  cliTurn?: { summary?: string };
  /** Pedidos de permissão do turno, na ordem em que chegaram. */
  permissions?: PermissionEntry[];
  /** Avisos do daemon no turno. */
  notices?: NoticeLine[];
  /** O que o agent-vision contou ao agent junto da mensagem que abriu o turno (ADR 0105). */
  turnNotes?: TurnNote[];
  /** O turno foi aberto pelo daemon para o agent corrigir um painel da resposta anterior. */
  panelFix?: Omit<PanelRefusal, "panels">;
  /** O turno foi aberto para corrigir um painel da resposta anterior: o resultado da tarefa continua sendo o dela. */
  fixesPanel?: true;
  /** Painéis desta resposta que voltaram ao agent com erro: aparecem recolhidos. */
  panelRefused?: PanelRefusal;
  /** O plano inteiro que o agent mandou neste turno (o `todo_list` do Codex); o último vale. */
  plan?: PlanItem[];
  /** Dá para voltar a esta mensagem do usuário: o `seq` dela no log (ADR 0059). */
  rewindTo?: number;
  /** A conversa voltou para logo depois desta mensagem, com tantos arquivos. */
  rewound?: { files: number };
  /** Os comandos do agent-vision que o usuário rodou depois desta mensagem. */
  commandRuns?: ChatCommandLine[];
  /** Os comandos de barra que a CLI informou no começo do turno (`session_started`). */
  commands?: string[];
  /** O que a CLI diz deles, uma vez por processo. */
  commandDetails?: CommandDetail[];
}

/** Um comando do agent-vision na conversa. */
export type ChatCommandLine = Omit<Extract<EventKind, { type: "chat_command" }>, "type"> & { seq: number };

export type TranscriptMessage = UIMessage & { metadata?: TranscriptMetadata };

type ToolCallPart = Extract<MessagePart, { type: "tool-call" }>;
type ToolResultPart = Extract<MessagePart, { type: "tool-result" }>;
type TranscriptEvent = EventKind & { seq: number; ts: string };

/**
 * Monta a conversa a partir dos eventos, aos poucos: cada chamada processa só os eventos novos. Um
 * evento só mexe na última mensagem (ou cria outra), então as anteriores saem com a mesma identidade
 * e o `memo` das mensagens na tela vale. Lista que não continua a anterior (outra tarefa, eventos
 * relidos) recomeça do zero.
 */
export function createTranscript() {
  let messages: TranscriptMessage[] = [];
  let published: TranscriptMessage[] = [];
  let processed = 0;
  let lastSeq = -1;
  /** O último array recebido: evento já lido trocado no cache (contagens do Codex) refaz a conversa. */
  let seen: ReadonlyArray<TranscriptEvent> = [];
  let assistant: TranscriptMessage | null = null;
  let turn: TurnMetadata | null = null;
  let turns = 0;
  let pendingWithoutId: ToolCallPart[] = [];
  let decided = false;
  let terminal = false;
  /** A CLI tem algo em segundo plano agora. */
  let background = false;
  // A troca só aparece se houver mensagem depois dela: abrir e fechar o terminal sem usar não deixa rastro.
  let shownIn: "terminal" | "app" = "app";
  const touched = new Set<TranscriptMessage>();
  // A mensagem de cada pedido de permissão: a decisão pode chegar com outra mensagem já aberta depois dela.
  const requests = new Map<string, TranscriptMessage>();
  const scriptOf = new Map<string, TranscriptMessage>();
  const scriptTitles = new Map<string, string>();
  // As mensagens que estão na conversa da CLI, contadas como o daemon conta (`session_ops::standing`): a primeira delas não
  // é ponto de volta, e o pedido que terminou sem a CLI abrir (cancelado na espera) não conta.
  let standing: number[] = [];
  let running = false;
  let unsent = false;

  const reset = () => {
    messages = [];
    published = [];
    processed = 0;
    lastSeq = -1;
    assistant = null;
    turn = null;
    turns = 0;
    pendingWithoutId = [];
    decided = false;
    terminal = false;
    background = false;
    shownIn = "app";
    touched.clear();
    requests.clear();
    scriptOf.clear();
    scriptTitles.clear();
    standing = [];
    running = false;
    unsent = false;
  };

  const follow = (e: TranscriptEvent) => {
    switch (e.type) {
      case "error":
      case "notice":
      case "turn_notes":
      case "chat_command":
        return;
      case "status":
        if (unsent && (e.status === "cancelled" || e.status === "failed")) standing.pop();
        running = e.status === "running";
        break;
      case "user_message":
        // Lida por uma ferramenta, ela não é uma mensagem na conversa da CLI.
        if (e.by_tool) return;
        standing.push(e.seq);
        break;
      case "delivery":
      case "watched":
      case "panel_refused":
        standing.push(e.seq);
        break;
      case "rewound":
        standing = standing.filter((seq) => seq < e.to);
        break;
    }
    unsent = !running && e.type === "user_message";
  };

  const push = (message: TranscriptMessage) => {
    const place = terminal ? "terminal" : "app";
    if (terminal || place !== shownIn) {
      message.metadata = { ...message.metadata, ...(terminal && { terminal }), ...(place !== shownIn && { section: place }) };
      shownIn = place;
    }
    messages.push(message);
    touched.add(message);
  };

  const ensureAssistant = (e: TranscriptEvent) => {
    if (!assistant) {
      turn = { errors: [], technical: [], startedAt: e.ts, number: Math.max(1, turns) };
      assistant = { id: `a-${e.seq}`, role: "assistant", parts: [], createdAt: new Date(e.ts), metadata: { turn } };
      push(assistant);
    }
    turn!.lastAt = e.ts;
    touched.add(assistant);
    return { message: assistant, meta: turn! };
  };

  const apply = (e: TranscriptEvent) => {
    switch (e.type) {
      case "user_message":
        turns++;
        assistant = null;
        turn = null;
        pendingWithoutId = [];
        push({
          id: `u-${e.seq}`,
          role: "user",
          parts: [{ type: "text", content: e.text }],
          createdAt: new Date(e.ts),
          ...(e.attachments?.length || e.parts?.length || e.origin || e.from || e.author || (e.message_id && standing.length)
            ? { metadata: { ...(e.parts?.length && { sent: e.parts }), ...(e.origin && { origin: e.origin }), ...(e.plugin && { plugin: e.plugin }), ...(e.from && { from: e.from }), ...(e.author && { author: e.author }), ...(e.attachments?.length && { attachments: e.attachments }), ...(e.message_id && standing.length > 0 && { rewindTo: e.seq }) } }
            : {}),
        });
        break;
      case "rewound": {
        // O que saiu do contexto do agent sai da tela; o log continua com tudo.
        const at = messages.findIndex((m) => m.id === `u-${e.to}`);
        if (at < 0) break;
        for (const gone of messages.splice(at)) touched.delete(gone);
        // Uma lista nova: a publicada está com quem desenha a tela.
        published = published.slice(0, at);
        assistant = null;
        turn = null;
        pendingWithoutId = [];
        const last = messages.at(-1);
        if (last) {
          last.metadata = { ...last.metadata, rewound: { files: e.files?.length ?? 0 } };
          touched.add(last);
        }
        break;
      }
      case "delivery": {
        turns++;
        assistant = null;
        turn = null;
        pendingWithoutId = [];
        const { message } = ensureAssistant(e);
        message.metadata = { ...message.metadata, deliveries: e.items, ...(e.notes?.length && { deliveryNotes: e.notes }) };
        break;
      }
      case "watched": {
        turns++;
        assistant = null;
        turn = null;
        pendingWithoutId = [];
        const { message } = ensureAssistant(e);
        message.metadata = { ...message.metadata, watched: e.items };
        break;
      }
      case "panel_refused": {
        // Quem chamou o agent foi o daemon, para ele corrigir um painel (ADR 0066).
        const wrong: TranscriptMessage | null = assistant;
        const fix = { problems: e.problems, attempt: e.attempt, max: e.max };
        turns++;
        assistant = null;
        turn = null;
        pendingWithoutId = [];
        const { message } = ensureAssistant(e);
        message.metadata = { ...message.metadata, fixesPanel: true };
        // O painel recolhido já conta a correção; sem ele à vista, quem conta é a linha do turno.
        if (wrong && e.panels?.length) {
          wrong.metadata = { ...wrong.metadata, panelRefused: { ...fix, panels: e.panels } };
          touched.add(wrong);
        } else {
          message.metadata = { ...message.metadata, panelFix: fix };
        }
        break;
      }
      case "cli_turn": {
        // Abre a resposta como uma entrega: quem chamou o agent foi a CLI, não o usuário.
        turns++;
        assistant = null;
        turn = null;
        pendingWithoutId = [];
        const { message } = ensureAssistant(e);
        message.metadata = { ...message.metadata, cliTurn: e.summary ? { summary: e.summary } : {} };
        break;
      }
      case "plan": {
        const { message } = ensureAssistant(e);
        message.metadata = { ...message.metadata, plan: e.items };
        break;
      }
      case "notice": {
        const { message } = ensureAssistant(e);
        const notice: NoticeLine = { seq: e.seq, ts: e.ts, text: e.text, at: message.parts.length };
        message.metadata = { ...message.metadata, notices: [...(message.metadata?.notices ?? []), notice] };
        break;
      }
      case "chat_command": {
        // Não é mensagem da conversa da CLI: fica depois da última, e o que vier abre outra.
        const last = messages.at(-1);
        if (!last) break;
        const { seq, command, text, title, run, output, failed } = e;
        last.metadata = { ...last.metadata, commandRuns: [...(last.metadata?.commandRuns ?? []), { seq, command, text, title, run, output, failed }] };
        touched.add(last);
        break;
      }
      case "turn_notes": {
        const { message } = ensureAssistant(e);
        message.metadata = { ...message.metadata, turnNotes: [...(message.metadata?.turnNotes ?? []), ...e.notes] };
        break;
      }
      case "permission_request": {
        const { message } = ensureAssistant(e);
        const entry: PermissionEntry = {
          requestId: e.request_id,
          tool: e.tool,
          input: e.input,
          suggestions: e.suggestions ?? [],
          ...(e.tool_use_id ? { toolUseId: e.tool_use_id } : {}),
          ...(e.description ? { description: e.description } : {}),
          ts: e.ts,
          at: message.parts.length,
        };
        message.metadata = { ...message.metadata, permissions: [...(message.metadata?.permissions ?? []), entry] };
        requests.set(e.request_id, message);
        break;
      }
      case "permission_decision": {
        // Vale a primeira decisão, como no daemon.
        const message = requests.get(e.request_id);
        const permissions = message?.metadata?.permissions;
        if (!message || !permissions) break;
        const decision: NonNullable<PermissionEntry["decision"]> = {
          allow: e.allow,
          by: e.by,
          ...(e.message ? { message: e.message } : {}),
          ...(e.suggestion != null ? { suggestion: e.suggestion } : {}),
          ...(e.answers && Object.keys(e.answers).length > 0 ? { answers: e.answers as Record<string, string> } : {}),
          ts: e.ts,
        };
        message.metadata = {
          ...message.metadata,
          permissions: permissions.map((p) => (p.requestId === e.request_id && !p.decision ? { ...p, decision } : p)),
        };
        touched.add(message);
        break;
      }
      case "terminal":
        terminal = e.open;
        assistant = null;
        turn = null;
        pendingWithoutId = [];
        break;
      case "message":
        ensureAssistant(e).message.parts.push({ type: "text", content: e.text });
        break;
      case "thinking":
        ensureAssistant(e).message.parts.push({ type: "thinking", content: e.text });
        break;
      case "tool_call": {
        const part: ToolCallPart = {
          type: "tool-call",
          id: e.id ?? `call-${e.seq}`,
          name: e.name,
          arguments: JSON.stringify(e.input ?? {}),
          input: e.input,
          state: "input-complete",
        };
        const { message } = ensureAssistant(e);
        message.parts.push(part);
        // Muda no lugar: copiar o mapa a cada uma das centenas de chamadas de um turno pesaria.
        const calls = (message.metadata ??= {});
        (calls.spans ??= {})[part.id] = { start: e.ts };
        if (e.script) {
          (calls.scripts ??= {})[part.id] = e.script;
          scriptOf.set(e.script, message);
          const title = scriptTitles.get(e.script);
          if (title) (calls.scriptTitles ??= {})[e.script] = title;
        }
        if (e.full_content) (calls.fullContent ??= {})[part.id] = e.full_content;
        if (e.parent) message.metadata = { ...message.metadata, parents: { ...message.metadata?.parents, [part.id]: e.parent } };
        if (!e.id && e.name !== "file_change" && e.name !== "web_search") pendingWithoutId.push(part);
        break;
      }
      case "script": {
        // Vem antes das chamadas (histórico) ou depois delas (ao vivo), até com outra mensagem já aberta.
        scriptTitles.set(e.id, e.title);
        const message = scriptOf.get(e.id);
        if (!message) break;
        ((message.metadata ??= {}).scriptTitles ??= {})[e.id] = e.title;
        touched.add(message);
        break;
      }
      case "tool_result": {
        const toolCallId = e.id ?? pendingWithoutId.shift()?.id ?? `result-${e.seq}`;
        const part: ToolResultPart = {
          type: "tool-result",
          toolCallId,
          content: e.output,
          state: e.is_error ? "error" : "complete",
          ...(e.is_error ? { error: e.output } : {}),
        };
        const { message } = ensureAssistant(e);
        message.parts.push(part);
        const span = message.metadata?.spans?.[toolCallId];
        if (span) span.end = e.ts;
        if (e.patch) ((message.metadata ??= {}).patches ??= {})[toolCallId] = e.patch;
        if (e.full_chars) message.metadata = { ...message.metadata, fullChars: { ...message.metadata?.fullChars, [toolCallId]: e.full_chars } };
        if (e.images?.length) message.metadata = { ...message.metadata, toolImages: { ...message.metadata?.toolImages, [toolCallId]: e.images } };
        break;
      }
      case "result": {
        const { meta } = ensureAssistant(e);
        meta.outcome = { isError: e.is_error, costUsd: e.cost_usd, durationMs: e.duration_ms, ...(e.stop && { stop: e.stop }) };
        meta.endedAt = e.ts;
        if (background) meta.background = "running";
        break;
      }
      case "background_tasks":
        background = e.tasks.length > 0;
        if (!background && turn?.background) {
          turn.background = "ended";
          touched.add(assistant!);
        }
        break;
      case "error": {
        const { meta } = ensureAssistant(e);
        meta.errors.push(e.message);
        meta.technical.push({ seq: e.seq, ts: e.ts, kind: "error", text: e.message });
        break;
      }
      case "stderr":
      case "raw":
        ensureAssistant(e).meta.technical.push({ seq: e.seq, ts: e.ts, kind: e.type, text: e.line });
        break;
      case "session_started": {
        const { message, meta } = ensureAssistant(e);
        meta.technical.push({
          seq: e.seq,
          ts: e.ts,
          kind: "session",
          sessionId: e.session_id,
          model: e.model,
        });
        if (e.commands?.length) message.metadata = { ...message.metadata, commands: e.commands };
        if (e.command_details?.length) message.metadata = { ...message.metadata, commandDetails: e.command_details };
        break;
      }
      case "status":
        if (turn?.outcome && (e.status === "cancelled" || e.status === "failed")) {
          turn.interrupted = true;
          touched.add(assistant!);
        }
        break;
      case "rate_limit":
      case "context":
      case "partial":
        break;
    }
  };

  // A mensagem mexida sai como objeto novo (e o turno dela também); as outras, como estavam.
  const publish = () => {
    published = messages.map((m, i) => {
      if (!touched.has(m) && published[i]) return published[i];
      const meta = m.metadata;
      return {
        ...m,
        parts: [...m.parts],
        ...(meta ? { metadata: { ...meta, ...(meta.turn ? { turn: { ...meta.turn, errors: [...meta.turn.errors], technical: [...meta.turn.technical] } } : {}) } } : {}),
      };
    });
    touched.clear();
    return published;
  };

  return {
    /**
     * A conversa com os eventos dados. `initialPrompt`: o pedido da tarefa, para as tarefas antigas
     * que não gravaram a instrução inicial como evento.
     */
    update(events: ReadonlyArray<TranscriptEvent>, initialPrompt?: InitialPrompt): TranscriptMessage[] {
      const continues = events.length >= processed && (processed === 0 || events[processed - 1]?.seq === lastSeq);
      const replaced = continues && events !== seen && seen.length >= processed && events.some((e, i) => i < processed && e !== seen[i]);
      seen = events;
      if (!continues || replaced) reset();
      if (events.length === processed && published.length) return published;
      for (let i = processed; i < events.length; i++) {
        const e = events[i];
        if (!decided && e.type !== "status" && e.type !== "terminal") {
          decided = true;
          if (e.type !== "user_message" && initialPrompt) {
            apply({ type: "user_message", ...initialPrompt, seq: 0 });
          }
        }
        apply(e);
        follow(e);
      }
      processed = events.length;
      lastSeq = events.at(-1)?.seq ?? -1;
      return publish();
    },
  };
}

type InitialPrompt = { text: string; parts?: SentPart[]; origin?: MessageOrigin; ts: string };

// Tarefas anteriores aos turnos não têm `user_message`: a instrução inicial vem do prompt.
function initialPrompt(task: Task, events: ReadonlyArray<TaskEvent>): InitialPrompt {
  return { text: task.prompt, parts: task.parts, origin: task.origin, ts: events[0]?.ts ?? task.created_at };
}

/** A conversa inteira de uma vez (sem reaproveitar nada). */
export function eventsToMessages(task: Task, events: TaskEvent[]): TranscriptMessage[] {
  return updateTranscript(createTranscript(), task, events);
}

export function transcriptMessages(events: Iterable<TranscriptEvent>): TranscriptMessage[] {
  return createTranscript().update([...events]);
}

/** Como [`eventsToMessages`], reaproveitando o que já foi montado em `transcript`. */
export function updateTranscript(
  transcript: ReturnType<typeof createTranscript>,
  task: Task,
  events: ReadonlyArray<TaskEvent>,
): TranscriptMessage[] {
  if (!events.length) {
    // Antes do primeiro evento a conversa mostra o pedido.
    return createTranscript().update([{ type: "user_message", ...initialPrompt(task, events), seq: 0 }]);
  }
  return transcript.update(events, initialPrompt(task, events));
}

/**
 * Põe a resposta parcial no fim da conversa: na última resposta do agent ou numa nova, se a última
 * mensagem for do usuário. Só a última mensagem muda de identidade.
 */
export function withPartial(messages: TranscriptMessage[], partial: TaskPartial | null | undefined): TranscriptMessage[] {
  if (!partial?.text) return messages;
  const streaming = { thinking: partial.thinking, text: partial.text };
  const last = messages.at(-1);
  if (last?.role === "assistant") {
    return [...messages.slice(0, -1), { ...last, metadata: { ...last.metadata, streaming } }];
  }
  // O id é o que a resposta terá quando o primeiro evento dela for gravado (`a-<seq>`, ver `ensureAssistant`):
  // a mensagem continua a mesma na tela e o texto não anima de novo.
  return [...messages, { id: `a-${partial.seq + 1}`, role: "assistant", parts: [], metadata: { streaming } }];
}

/** Como [`withPartial`], com o texto como a parte que ele vai ser quando for gravado; o raciocínio fica de fora. */
export function withPartialText(messages: TranscriptMessage[], partial: TaskPartial | null | undefined): TranscriptMessage[] {
  if (!partial?.text || partial.thinking) return messages;
  const all = withPartial(messages, partial);
  const last = all.at(-1)!;
  return [...all.slice(0, -1), { ...last, parts: [...last.parts, { type: "text", content: partial.text }] }];
}

export function turnOf(message: UIMessage): TurnMetadata | undefined {
  return (message as TranscriptMessage).metadata?.turn;
}

export function metadataOf(message: UIMessage): TranscriptMetadata | undefined {
  return (message as TranscriptMessage).metadata;
}

/** A mensagem tem um pedido de permissão ainda sem decisão. */
export function hasOpenPermission(message: UIMessage): boolean {
  return metadataOf(message)?.permissions?.some((p) => !p.decision) ?? false;
}

/**
 * O pedido de permissão mais antigo ainda sem decisão no turno em andamento (a última resposta do agent): é ele que
 * vai no lugar do campo da conversa. Pedido aberto de um turno anterior ficou sem decisão (o daemon caiu) e não
 * se responde mais, como no `Transcript`.
 */
export function openPermission(messages: ReadonlyArray<UIMessage>): PermissionEntry | null {
  const last = messages.findLast((m) => m.role === "assistant");
  return (last && metadataOf(last)?.permissions?.find((p) => !p.decision)) ?? null;
}

/**
 * A parte da conversa que é o resultado da tarefa, para ela virar o cartão em vez de repetir o texto. Depois de corrigir um
 * painel, o resultado é a resposta original com o painel trocado, que não está inteira em lugar nenhum: o cartão é o painel
 * corrigido. Se a correção não terminou, é a resposta original, uma ou mais mensagens acima.
 */
export function resultPlace(messages: ReadonlyArray<UIMessage>, text: string): { id: string; part: number; whole: boolean } | null {
  const normalize = (value: string) => value.replace(/\s+/g, " ").trim();
  const wanted = normalize(text);
  let fixed: { id: string; part: number; whole: boolean } | null = null;
  for (let i = messages.length - 1; i >= 0; i--) {
    const m = messages[i]!;
    if (m.role !== "assistant") continue;
    const part = m.parts.findLastIndex((p) => p.type === "text" && normalize(p.content) === wanted);
    if (part >= 0) return { id: m.id, part, whole: true };
    if (!metadataOf(m)?.fixesPanel) break;
    const outcome = turnOf(m)?.outcome;
    const last = m.parts.findLastIndex((p) => p.type === "text");
    if (!fixed && last >= 0 && outcome && !outcome.isError) fixed = { id: m.id, part: last, whole: false };
  }
  return fixed;
}

/** O texto das partes de texto de uma mensagem. */
export function messageText(message: UIMessage): string {
  return message.parts
    .map((p) => (p.type === "text" ? p.content : ""))
    .filter(Boolean)
    .join("\n\n");
}

/** As mensagens que o usuário mandou, da mais nova para a mais velha, sem repetir (histórico do ↑), com o que foi junto de cada uma.
 * A tela e a pergunta respondida ficam de fora: valem as de agora. */
export function userHistory(messages: ReadonlyArray<UIMessage>): PastPrompt[] {
  const seen = new Set<string>();
  const out: PastPrompt[] = [];
  for (const message of messages.toReversed()) {
    if (message.role !== "user") continue;
    const read = readMessage(message);
    const text = read.text.trim();
    if (!text || !fromUser(read) || seen.has(text)) continue;
    seen.add(text);
    out.push({ text, parts: returnable(read.parts).filter((part) => part.type !== "screen" && part.type !== "answer") });
  }
  return out;
}
