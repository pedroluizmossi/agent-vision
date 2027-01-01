// SDK dos plugins do agent-vision em TypeScript: um arquivo só, sem dependências.
//
// O `av plugin new --lang ts` copia este arquivo para dentro do plugin, ao lado do `main.ts`: no sandbox não há
// rede nem `node_modules` de fora da pasta do plugin. Roda direto no `node` do sistema (22.18 ou mais novo, que
// tira os tipos sozinho), sem compilar; por isso só usa sintaxe que o node sabe apagar (nada de `enum`,
// `namespace` ou propriedade no construtor).
//
// O protocolo (docs/referencia/plugins.md): JSON-RPC 2.0 na entrada e na saída padrão, uma mensagem por linha.
// Este SDK lê as linhas, chama os métodos do seu objeto `Plugin` (cada pedido é uma promessa: vários ao mesmo
// tempo), casa as respostas dos pedidos `api` pelo `id` e escreve as respostas.
//
// Regras:
// - A saída padrão é do protocolo: nada de `console.log` num plugin. Use `ctx.info(...)` (vai para o log do
//   plugin, com nível) ou `console.error` (a saída de erro também vai para o log).
// - `shutdown` chama `plugin.shutdown`, responde e encerra o processo, como o daemon espera.
// - `config_changed` atualiza `ctx.config` antes de chamar `plugin.configChanged`.
// - Método que o plugin não implementa responde o erro -32601.

/** A versão do protocolo que este SDK fala (`api` do manifesto). */
export const API_VERSION = 1;

/** Códigos de erro do JSON-RPC e do agent-vision. */
export const codes = {
  /** Erro do próprio plugin (fora da faixa reservada do JSON-RPC). */
  PLUGIN_ERROR: 1,
  INVALID_PARAMS: -32602,
  METHOD_NOT_FOUND: -32601,
  INTERNAL: -32603,
  /** A conexão fechou antes da resposta. */
  CLOSED: -32000,
  /** O outro lado não respondeu no prazo. */
  TIMEOUT: -32001,
  /** Pedidos demais ao mesmo tempo. */
  BUSY: -32002,
  /** A ponte recusou o pedido `api`. */
  REFUSED: -32003,
  // Respostas de um provedor (docs/referencia/provedores.md).
  /** Um estado que o item não aceita, uma configuração incompleta. */
  INVALID: 400,
  /** O item, o repositório ou o pull request não existe. */
  NOT_FOUND: 404,
  /** O destino mudou desde que a operação começou. */
  CONFLICT: 409,
  /** O recurso está desligado no serviço (as issues de um repositório). */
  DISABLED: 410,
  /** Falta o servidor, o programa ou o login do serviço nesta máquina. */
  NOT_CONFIGURED: 412,
} as const;

/** Prazo de um pedido `api` (o da ponte é 330 s). */
const API_TIMEOUT_MS = 340_000;

/** Um erro JSON-RPC: o que um manipulador lança e o que um pedido `api` pode receber. */
export class PluginError extends Error {
  code: number;

  constructor(message: string, code: number = codes.PLUGIN_ERROR) {
    super(message);
    this.code = code;
  }

  static invalidParams(message: string): PluginError {
    return new PluginError(message, codes.INVALID_PARAMS);
  }

  static methodNotFound(method: string): PluginError {
    return new PluginError(`método desconhecido: ${method}`, codes.METHOD_NOT_FOUND);
  }
}

// ------------------------------------------------------------------ tipos do protocolo

export type Config = Record<string, unknown>;

/** Blocos declarativos das respostas de ui/render e ui/action. */
export type PluginTone = "info" | "accent" | "danger" | "warning" | "success" | "muted";
export interface PluginChoice { id: string; label: string }
export interface PluginInput extends PluginChoice {
  required?: boolean; kind?: "text" | "select" | "date" | "time" | "textarea" | "project" | "task"; options?: PluginChoice[]; value?: string;
}
export type PluginBlock =
  | { type: "progress"; label: string; value: number; max: number }
  | { type: "tabs"; id: string; label: string; value: string; options: (PluginChoice & { count?: number | null; tone?: PluginTone | null })[] }
  | { type: "search"; id: string; label: string; value: string }
  | { type: "compose"; id: string; prompt: string; delegate?: boolean }
  | { type: "delegate"; id: string; prompt: string; project?: string | null }
  | { type: "list"; id: string; group?: string | null; tone?: PluginTone | null; items: (PluginChoice & { task?: string | null; project?: string | null; detail?: string; checked?: boolean | null })[]; menu?: PluginChoice[] }
  | { type: "markdown"; text: string }
  | { type: "chart"; label: string; points: { label: string; value: number }[] }
  | { type: "table"; columns: string[]; rows: string[][] }
  | { type: "form"; id: string; label: string; inline?: boolean; inputs: PluginInput[] }
  | { type: "button"; id: string; label: string }
  | { type: "mcp_app"; uri: string; title?: string; height?: number; full_bleed?: boolean };
export interface PluginPanelData { badge?: number; text?: string; fields?: Record<string, string>; blocks?: PluginBlock[] }
export interface PluginInteraction { id: string; values: Record<string, string> }

/** O alvo do menu de contexto: só um identificador, o daemon não abre o arquivo nem a sessão. */
export type MenuResource =
  | { kind: "file"; path: string }
  | { kind: "session"; agent: string; id: string };

export interface PanelRequest {
  surface?: "dashboard" | "chat" | "message" | "project" | "file" | "session" | "task_details" | "composer_toolbar" | "composer_chip"
    | "chat_header" | "chat_banner" | "turn_footer" | "settings_section";
  project_id?: string | null;
  id: string;
  task_id?: string | null;
  interaction?: PluginInteraction;
  /** Nos menus de arquivo e de sessão. */
  resource?: MenuResource;
}

export interface Init {
  protocol?: {version: string; capabilities: string[]};
  credentials?: Record<string, string>;
  api: number;
  plugin: { id: string; version: string };
  /** A configuração efetiva (com os padrões do esquema). */
  config: Config;
  /** A pasta gravável do plugin (também o `HOME` e o diretório de trabalho). */
  data_dir: string;
}

/** Uma mudança do feed (`GET /api/changes`). Uma mudança repetida tem o mesmo `seq`. */
export interface Change {
  seq: number;
  task_id: string;
  /** `created`, `status` ou `deleted`. */
  kind: string;
  from_status?: string | null;
  to_status?: string | null;
  at?: string;
  [key: string]: unknown;
}

export interface Changes {
  changes: Change[];
  next: number;
  /** O cursor ficou para trás da retenção do feed: releia as listas pela API. */
  reset: boolean;
}

/** Um acontecimento para `ctx.fire`. `title`, `url` e `body` chegam ao agent como dados de terceiros, nunca como instrução. */
export interface Fire {
  /** O id do evento no manifesto. */
  trigger: string;
  /** O que distingue este acontecimento de outro, como o id do alerta no serviço (até 200 caracteres). */
  key: string;
  title: string;
  url?: string;
  body?: string;
  /** O projeto de que ele trata. Sem ele, cada bot roda no projeto da casa dele. */
  project_id?: string;
}

/** Uma ferramenta MCP (o nome final é `<id do plugin>__<name>`). */
export interface Tool {
  name: string;
  description: string;
  inputSchema: Record<string, unknown>;
  annotations?: Record<string, unknown>;
  _meta?: Record<string, unknown>;
}

/** Recurso `ui://` devolvido em `resources/read` para um MCP App. */
export interface UiResourceContent {
  uri: string;
  mimeType: string;
  /** HTML inline (até 1 MiB) ou `file`: caminho relativo dentro da pasta do plugin (até 16 MiB). */
  text?: string;
  file?: string;
}

export interface UiResourceResult {
  contents: UiResourceContent[];
}

export interface ToolContext {
  autonomy?: string;
  project_id?: string | null;
  task_id?: string;
  config?: Config;
  /** As imagens da tarefa que o agent entregou nos argumentos marcados com `"x-av-image": true`, pelo nome do argumento. */
  images?: Record<string, { mime_type: string; data: string }>;
}

/** Uma ferramenta. `readOnly` diz se ela só consulta: a que diz `false` não chega à tarefa que só lê. */
export function tool(name: string, description: string, inputSchema: Record<string, unknown>, readOnly?: boolean): Tool {
  return { name, description, inputSchema, ...(readOnly === undefined ? {} : { annotations: { readOnlyHint: readOnly } }) };
}

export interface ToolList {
  tools: Tool[];
  instructions?: string;
}

export interface ToolResult {
  content: Record<string, unknown>[];
  isError?: boolean;
}

/** Um texto como resultado de ferramenta. */
export function text(value: string): ToolResult {
  return { content: [{ type: "text", text: value }] };
}

/** Erro da ferramenta (o agent vê a mensagem; não é erro de protocolo). */
export function toolError(value: string): ToolResult {
  return { ...text(value), isError: true };
}

/** O projeto de um pedido `work_items/*`: a fonte vale para todo projeto cadastrado. */
export interface Project {
  id: string;
  path: string;
  name: string;
  /** A configuração efetiva para este projeto (a global com as chaves do projeto por cima). */
  config?: Config;
  /** O repositório do projeto, quando o remote dele é de um provedor conhecido. */
  remote?: { provider: string; host: string; owner: string; repo: string };
}

/** Um work item. O daemon confere tudo (formato do id, tetos, `https://`). */
export interface WorkItem {
  id: string;
  title: string;
  kind?: string;
  state?: string;
  column?: string;
  url?: string;
  labels?: string[];
  assignees?: string[];
  updated_at?: string;
  body?: string;
  comments?: { author?: string; created_at?: string; body: string }[];
  [key: string]: unknown;
}

export interface State {
  id: string;
  label: string;
  current: boolean;
}

/** A resposta de um pedido `api`: um `403` ou `404` não é erro de protocolo, vem em `status`. */
export interface ApiResponse {
  status: number;
  body: unknown;
}

type Maybe<T> = T | Promise<T>;

/** Os manipuladores. Todos são opcionais: implemente os do que o manifesto declara em `[contributes]`. */
export interface Plugin {
  panel?(ctx: Context, request: PanelRequest, screen: boolean): Maybe<PluginPanelData>;
  extension?(ctx: Context, method: string, params: Record<string, unknown>): Maybe<unknown>;
  notify?(ctx: Context, method: "schedule" | "event", params: Record<string, unknown>): Maybe<void>;
  /** O primeiro pedido; devolva um objeto qualquer (o daemon só registra). Erro deixa o plugin `crashed`. */
  initialize?(ctx: Context, init: Init): Maybe<Record<string, unknown> | void>;
  /** Um lote do feed: terminar sem erro confirma o lote; erro faz o daemon repetir. */
  changes?(ctx: Context, changes: Changes): Maybe<void>;
  tools?(ctx: Context): Maybe<ToolList>;
  callTool?(ctx: Context, name: string, args: Record<string, unknown>, context: ToolContext): Maybe<ToolResult>;
  /** `resources/read`: devolve HTML inline ou arquivo relativo da pasta do plugin para um MCP App (`ui://`). */
  readResource?(ctx: Context, uri: string): Maybe<UiResourceResult>;
  listWorkItems?(ctx: Context, project: Project, query: string | null): Maybe<WorkItem[]>;
  getWorkItem?(ctx: Context, project: Project, id: string): Maybe<WorkItem | null>;
  commentWorkItem?(ctx: Context, project: Project, id: string, body: string): Maybe<void>;
  workItemStates?(ctx: Context, project: Project, id: string): Maybe<State[]>;
  setWorkItemState?(ctx: Context, project: Project, id: string, state: string): Maybe<void>;
  configChanged?(ctx: Context, config: Config): Maybe<void>;
  shutdown?(ctx: Context): Maybe<void>;
}

interface Waiting {
  resolve: (message: Record<string, unknown>) => void;
  timer: ReturnType<typeof setTimeout>;
}

// ------------------------------------------------------------------ contexto

/** O lado do plugin da conexão: a ponte para a API do daemon, o log e o que o `initialize` trouxe. */
export class Context {
  /** A configuração efetiva (a do `initialize`, trocada a cada `config_changed`). */
  config: Config = {};
  plugin: { id: string; version: string } | null = null;
  dataDir: string | null = null;
  #write: (line: string) => void;
  #pending = new Map<number, Waiting>();
  #nextId = 1;
  credentials: Record<string, string> = {};
  credential(name: string) { return this.credentials[name]; }
  readFile(project_id: string, path: string) { return this.request("project/read", { project_id, path }); }
  httpsGet(url: string) { return this.request("https/get", { url }); }
  /**
   * Avisa de um evento que o manifesto declara em `[[contributes.triggers]]`: os bots em que o usuário o escolheu rodam.
   * Devolve quantas execuções abriram. O mesmo `key` não dispara de novo.
   */
  async fire(event: Fire): Promise<number> {
    return ((await this.request("triggers/fire", { ...event })) as { fired: number }).fired;
  }
  /**
   * Um pedido HTTPS a um domínio liberado em `http` (Acessos e extensões). A credencial é posta pelo daemon, e o plugin não
   * a vê. `json`: o corpo; um `{"$file": id}` vira o conteúdo do arquivo em base64. `form`: os campos de um
   * formulário com arquivo, no lugar de `json`; um arquivo do daemon é `{"$file": id, name: "fala.wav", type: "audio/wav"}`.
   * `save`: a resposta fica num arquivo do daemon, e volta só o id dele.
   */
  http(method: string, url: string, options: { headers?: Record<string, string>; json?: unknown; form?: Record<string, unknown>; save?: boolean } = {}) {
    return this.request("http/request", { method, url, headers: {}, save: false, ...options }) as Promise<{ status: number; text: string; file?: string }>;
  }
  #closed = false;

  constructor(write: (line: string) => void) {
    this.#write = write;
  }

  /** Escreve uma mensagem (uma linha). */
  send(message: Record<string, unknown>): void {
    this.#write(`${JSON.stringify(message)}\n`);
  }

  /** Uma linha no log do plugin. `level`: `debug`, `info`, `warn` ou `error`. */
  log(level: string, message: string): void {
    this.send({ jsonrpc: "2.0", method: "log", params: { level, message } });
  }

  debug(message: string): void {
    this.log("debug", message);
  }

  info(message: string): void {
    this.log("info", message);
  }

  warn(message: string): void {
    this.log("warn", message);
  }

  error(message: string): void {
    this.log("error", message);
  }

  /**
   * Chama a API REST do daemon pela ponte, com a identidade do plugin (só as rotas dos escopos aprovados; fora
   * deles, `status` 403). `query`: objeto de textos, números ou booleanos (ou listas deles).
   */
  api(method: string, path: string, options: { query?: Record<string, unknown>; body?: unknown } = {}): Promise<ApiResponse> {
    const params: Record<string, unknown> = { method, path };
    if (options.query !== undefined) params.query = options.query;
    if (options.body !== undefined) params.body = options.body;
    return this.request("api", params) as Promise<ApiResponse>;
  }

  private request(method: string, params: Record<string, unknown>): Promise<unknown> {
    if (this.#closed) return Promise.reject(new PluginError("a conexão com o daemon fechou", codes.CLOSED));
    const id = this.#nextId++;
    return new Promise<unknown>((resolve, reject) => {
      const timer = setTimeout(() => {
        this.#pending.delete(id);
        reject(new PluginError("o daemon não respondeu ao pedido api", codes.TIMEOUT));
      }, API_TIMEOUT_MS);
      this.#pending.set(id, {
        timer,
        resolve: (reply) => {
          const error = reply.error as { code?: number; message?: string } | undefined;
          if (error) reject(new PluginError(error.message ?? "erro sem mensagem", error.code ?? codes.INTERNAL));
          else resolve(reply.result as ApiResponse);
        },
      });
      try {
        this.send({ jsonrpc: "2.0", id, method, params });
      } catch (e) {
        // Parâmetros que não viram JSON: ninguém vai responder, e o prazo seguraria o pedido e o processo.
        this.#pending.delete(id);
        clearTimeout(timer);
        reject(e);
      }
    });
  }

  get(path: string): Promise<ApiResponse> {
    return this.api("GET", path);
  }

  post(path: string, body: unknown): Promise<ApiResponse> {
    return this.api("POST", path, { body });
  }

  put(path: string, body: unknown): Promise<ApiResponse> {
    return this.api("PUT", path, { body });
  }

  delete(path: string): Promise<ApiResponse> {
    return this.api("DELETE", path);
  }

  /** Entrega a resposta a um pedido `api` que espera. */
  deliver(message: Record<string, unknown>): void {
    const id = typeof message.id === "number" ? message.id : NaN;
    const waiting = this.#pending.get(id);
    if (!waiting) return;
    this.#pending.delete(id);
    clearTimeout(waiting.timer);
    waiting.resolve(message);
  }

  /** A conexão fechou: quem espera um pedido `api` recebe erro na hora. */
  close(): void {
    this.#closed = true;
    for (const [id, waiting] of this.#pending) {
      this.#pending.delete(id);
      clearTimeout(waiting.timer);
      waiting.resolve({ error: { code: codes.CLOSED, message: "a conexão com o daemon fechou" } });
    }
  }
}

// ------------------------------------------------------------------ o laço

function call<T>(handler: ((...args: never[]) => T) | undefined, method: string): (...args: unknown[]) => T {
  if (!handler) throw PluginError.methodNotFound(method);
  return handler as unknown as (...args: unknown[]) => T;
}

async function dispatch(plugin: Plugin, ctx: Context, method: string, params: Record<string, unknown>): Promise<unknown> {
  const project = { ...((params.project ?? {}) as Project) };
  if (params.config && typeof params.config === "object") project.config = params.config as Config;
  const id = String(params.id ?? "");
  if (method !== "initialize" && plugin.extension) {
    const result = await plugin.extension(ctx, method, params);
    if (result !== undefined) return result;
  }
  if ((method === "ui/render" || method === "ui/action") && plugin.panel) {
    if (typeof params.id !== "string") throw PluginError.invalidParams("falta `id`");
    return plugin.panel(ctx, params as unknown as PanelRequest, method === "ui/render");
  }
  switch (method) {
    case "initialize": {
      const init = params as unknown as Init;
      ctx.credentials = init.credentials ?? {};
      ctx.config = init.config ?? {};
      ctx.plugin = init.plugin ?? null;
      ctx.dataDir = init.data_dir ?? null;
      const info = plugin.initialize ? await plugin.initialize(ctx, init) : undefined;
      return { ...(init.protocol?.version === "1.1" ? {protocol:init.protocol} : {}), ...info };
    }
    case "schedule":
    case "event":
      await plugin.notify?.(ctx, method, params);
      return {};
    case "changes":
      await call(plugin.changes?.bind(plugin), method)(ctx, params as unknown as Changes);
      return {};
    case "tools/list":
      return await call(plugin.tools?.bind(plugin), method)(ctx);
    case "tools/call": {
      if (typeof params.name !== "string") throw PluginError.invalidParams("falta `name`");
      const args = (params.arguments ?? {}) as Record<string, unknown>;
      return await call(plugin.callTool?.bind(plugin), method)(ctx, params.name, args, params.context ?? {});
    }
    case "resources/read": {
      if (typeof params.uri !== "string") throw PluginError.invalidParams("falta `uri`");
      return await call(plugin.readResource?.bind(plugin), method)(ctx, params.uri);
    }
    case "work_items/list": {
      const query = typeof params.query === "string" ? params.query : null;
      return { items: await call(plugin.listWorkItems?.bind(plugin), method)(ctx, project, query) };
    }
    case "work_items/get":
      return { item: (await call(plugin.getWorkItem?.bind(plugin), method)(ctx, project, id)) ?? null };
    case "work_items/comment":
      if (typeof params.body !== "string") throw PluginError.invalidParams("falta `body`");
      await call(plugin.commentWorkItem?.bind(plugin), method)(ctx, project, id, params.body);
      return {};
    case "work_items/states":
      return { states: await call(plugin.workItemStates?.bind(plugin), method)(ctx, project, id) };
    case "work_items/set_state":
      if (typeof params.state !== "string") throw PluginError.invalidParams("falta `state`");
      await call(plugin.setWorkItemState?.bind(plugin), method)(ctx, project, id, params.state);
      return {};
    default:
      throw PluginError.methodNotFound(method);
  }
}

/** De onde o laço lê e para onde escreve (os testes trocam). */
export interface Io {
  input: NodeJS.ReadableStream;
  write: (line: string) => void;
  /** Depois do `shutdown`: o padrão encerra o processo. */
  exit: () => void;
}

/** Roda o plugin na entrada e na saída padrão até o `shutdown` (ou até a entrada fechar). */
export function run(plugin: Plugin, io: Partial<Io> = {}): Promise<void> {
  const write = io.write ?? ((line: string) => void process.stdout.write(line));
  const exit = io.exit ?? (() => process.stdout.write("", () => process.exit(0)));
  const ctx = new Context(write);
  const input: NodeJS.ReadableStream = io.input ?? process.stdin;
  const fail = (id: unknown, e: unknown) => {
    const code = e instanceof PluginError ? e.code : codes.INTERNAL;
    const message = e instanceof Error ? e.message : String(e);
    ctx.send({ jsonrpc: "2.0", id, error: { code, message } });
  };
  // Um resultado que não vira JSON (BigInt, ciclo) ainda responde, com erro, em vez de derrubar o plugin.
  const respond = (id: unknown, result: unknown) => {
    try {
      ctx.send({ jsonrpc: "2.0", id, result: result ?? null });
    } catch (e) {
      fail(id, e);
    }
  };
  return new Promise<void>((resolve) => {
    let rest = "";
    let finished = false;
    const finish = () => {
      if (finished) return;
      finished = true;
      input.off("data", read);
      input.pause();
      ctx.close();
      resolve();
    };
    // Só o `\n` separa mensagens. O `readline` do node 24 também corta em U+2028 e U+2029, que um texto dentro do JSON pode ter.
    const read = (chunk: string | Buffer) => {
      const parts = String(chunk).split("\n");
      parts[0] = rest + parts[0];
      rest = parts.pop() ?? "";
      for (const line of parts) if (!finished) receive(line);
    };
    input.setEncoding("utf8");
    input.on("data", read);
    input.on("end", () => {
      if (!finished) receive(rest);
      finish();
    });
    input.on("close", finish);
    function receive(line: string) {
      if (!line.trim()) return;
      let message: Record<string, unknown>;
      try {
        message = JSON.parse(line) as Record<string, unknown>;
      } catch {
        console.error("av-plugin-sdk: linha que não é JSON ignorada");
        return;
      }
      if (!message || typeof message !== "object" || Array.isArray(message)) {
        console.error("av-plugin-sdk: linha que não é objeto JSON ignorada");
        return;
      }
      const method = typeof message.method === "string" ? message.method : undefined;
      const hasId = message.id !== undefined && message.id !== null;
      const params = (message.params ?? {}) as Record<string, unknown>;
      if (!method && hasId) {
        ctx.deliver(message);
      } else if (method === "shutdown" && hasId) {
        Promise.resolve()
          .then(() => plugin.shutdown?.(ctx))
          .catch((e: unknown) => console.error(`av-plugin-sdk: shutdown falhou: ${String(e)}`))
          .finally(() => {
            respond(message.id, null);
            finish();
            exit();
          });
      } else if (method && !hasId) {
        if (method === "schedule" || method === "event") {
          Promise.resolve().then(() => plugin.notify?.(ctx, method, params)).catch(() => console.error("av-plugin-sdk: notificação falhou"));
        }
        if (method === "config_changed") {
          ctx.config = (params.config ?? {}) as Config;
          const config = ctx.config;
          Promise.resolve().then(() => plugin.configChanged?.(ctx, config)).catch((e: unknown) =>
            console.error(`av-plugin-sdk: configChanged falhou: ${String(e)}`),
          );
        }
      } else if (method && hasId) {
        dispatch(plugin, ctx, method, params)
          .then((result) => respond(message.id, result), (e: unknown) => fail(message.id, e))
          .catch((e: unknown) => console.error(`av-plugin-sdk: não deu para responder a ${method}: ${String(e)}`));
      }
    }
  });
}
