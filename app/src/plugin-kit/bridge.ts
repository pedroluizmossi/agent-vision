/**
 * A ponte entre a tela de um plugin e o app: JSON-RPC por `postMessage`, como no MCP Apps (`docs/referencia/extensoes.md`).
 * Ela faz a apresentação sozinha. O que chega antes de alguém escutar fica guardado, então a ordem dos scripts não importa.
 */
export interface AvContext {
  theme?: "light" | "dark";
  locale?: string;
  /** `inline` no cartão da conversa, `fullscreen` no painel e na tela cheia. */
  displayMode?: "inline" | "fullscreen";
  projectId?: string | null;
  /** É o painel do plugin, e não um cartão da conversa. */
  panel?: boolean;
}

interface Events {
  /** O tema, o idioma, o projeto ou o modo. Chama já com o de agora, e de novo a cada mudança. */
  context: AvContext;
  /** O resultado de uma ferramenta do plugin chamada por um agent, já lido do JSON. */
  result: unknown;
  /** Os argumentos dessa chamada. */
  input: Record<string, unknown>;
  /** A tela vai fechar: grave o que falta. O app espera até 1 segundo pela promessa. */
  close: undefined;
}
type Handler<K extends keyof Events> = (value: Events[K]) => unknown;
type Json = Record<string, unknown>;

/** O valor de um resultado de ferramenta: o estruturado, o JSON do texto ou o próprio texto. */
function valueOf(result: Json | null | undefined): unknown {
  if (result?.structuredContent !== undefined) return result.structuredContent;
  const text = textOf(result);
  if (text === undefined) return result ?? null;
  try {
    return JSON.parse(text);
  } catch {
    return text;
  }
}

function textOf(result: Json | null | undefined): string | undefined {
  const blocks = Array.isArray(result?.content) ? (result.content as Json[]) : [];
  const text = blocks.find((block) => typeof block?.text === "string")?.text;
  return text as string | undefined;
}

export function createBridge(win: Window = window) {
  const host = win.parent;
  const waiting = new Map<number, { resolve: (value: unknown) => void; reject: (error: Error) => void }>();
  const handlers: { [K in keyof Events]: Set<Handler<K>> } = { context: new Set(), result: new Set(), input: new Set(), close: new Set() };
  /** O último resultado e os últimos argumentos que ninguém escutou. */
  const missed: Partial<Events> = {};
  let context: AvContext = {};
  let known = false;
  let nextId = 1;

  const post = (message: Json) => host.postMessage({ jsonrpc: "2.0", ...message }, "*");
  const notify = (method: string, params: Json = {}) => post({ method, params });
  const request = (method: string, params: Json = {}) =>
    new Promise<unknown>((resolve, reject) => {
      const id = nextId++;
      waiting.set(id, { resolve, reject });
      post({ id, method, params });
    });

  /** Um manipulador que falha não cala os outros: o erro vai para a tela do app. */
  const run = <K extends keyof Events>(handler: Handler<K>, value: Events[K]) => (async () => handler(value))();
  const emit = <K extends "result" | "input">(name: K, value: Events[K]) => {
    if (!handlers[name].size) missed[name] = value;
    for (const handler of handlers[name]) void run(handler, value);
  };

  function setContext(params: Json) {
    const { theme, locale, displayMode, projectId } = params as AvContext;
    const panel = params["agent-vision/panel"] as boolean | undefined;
    const given = Object.entries({ theme, locale, displayMode, projectId, panel }).filter(([, value]) => value !== undefined);
    // O app repete o contexto logo depois da apresentação: sem novidade, ninguém é chamado.
    if (known && given.every(([name, value]) => context[name as keyof AvContext] === value)) return;
    context = { ...context, ...Object.fromEntries(given) };
    known = true;
    if (context.locale) win.document.documentElement.lang = context.locale;
    for (const handler of handlers.context) void run(handler, context);
  }

  win.addEventListener("message", (event: MessageEvent) => {
    const message = event.data as Json | null;
    if (event.source !== host || !message || message.jsonrpc !== "2.0") return;
    if (typeof message.method !== "string") {
      const entry = waiting.get(message.id as number);
      if (!entry) return;
      waiting.delete(message.id as number);
      const error = message.error as { message?: string } | undefined;
      if (error) entry.reject(new Error(error.message || "O app recusou o pedido."));
      else entry.resolve(message.result);
      return;
    }
    const params = (message.params ?? {}) as Json;
    if (message.method === "ui/notifications/host-context-changed") setContext(params);
    else if (message.method === "ui/notifications/tool-result") emit("result", valueOf(params));
    else if (message.method === "ui/notifications/tool-input") emit("input", (params.arguments ?? {}) as Json);
    else if (message.method === "ui/resource-teardown") {
      const closing = [...handlers.close].map((handler) => run(handler, undefined));
      void Promise.allSettled(closing).then(() => post({ id: message.id, result: {} }));
    } else if (message.id !== undefined) post({ id: message.id, error: { code: -32601, message: "método não suportado" } });
  });

  const ready = request("ui/initialize", { protocolVersion: "2025-11-21", appInfo: { name: "agent-vision-ui", version: "1" }, appCapabilities: {} })
    .then((result) => {
      setContext(((result as Json | null)?.hostContext ?? {}) as Json);
      notify("ui/notifications/initialized");
      return context;
    });

  return {
    /** Resolve com o contexto quando o app respondeu à apresentação. */
    ready,
    get context() {
      return context;
    },
    /** Escuta um acontecimento e devolve a função que para de escutar. */
    on<K extends keyof Events>(name: K, handler: Handler<K>): () => void {
      if (!handlers[name]) throw new Error(`av.on: "${name}" não existe. Use ${Object.keys(handlers).join(", ")}.`);
      handlers[name].add(handler);
      if (name === "context") {
        if (known) void run(handler as Handler<"context">, context);
      } else if (name in missed) {
        const value = missed[name] as Events[K];
        delete missed[name];
        void run(handler, value);
      }
      return () => void handlers[name].delete(handler);
    },
    /** Chama uma ferramenta do próprio plugin. Um erro dela rejeita a promessa com a mensagem. */
    async call(name: string, args: Json = {}): Promise<unknown> {
      const result = (await request("tools/call", { name, arguments: args })) as Json | null;
      if (result?.isError) throw new Error(textOf(result) || "A ferramenta falhou.");
      return valueOf(result);
    },
    /** Propõe um texto para a conversa. O usuário decide se o insere. */
    message: (text: string) => request("ui/message", { role: "user", content: [{ type: "text", text }] }),
    /** Propõe abrir um endereço `https://`. */
    openLink: (url: string) => request("ui/open-link", { url }),
    /** Pede a tela cheia (ou sai dela). Entrar espera o clique do usuário. */
    fullscreen: (on = true) => request("ui/request-display-mode", { mode: on ? "fullscreen" : "inline" }),
    /** A altura do cartão na conversa, de 48 a 1.200 px. */
    height: (px: number) => notify("ui/notifications/size-changed", { height: px }),
    /** O item que o painel mostra, o mesmo `meta.id` dos resultados. */
    showing: (id: string) => notify("ui/notifications/agent-vision/item", { id }),
  };
}
