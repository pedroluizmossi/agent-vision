import type { ProfileInfo } from "@/api";
import { findFrames, framePatterns, type FramePattern } from "@/lib/stack-trace";

/**
 * Cores e forma compacta do log dos serviços, aplicadas no app entre o WebSocket e o xterm (o fluxo
 * do daemon não muda). Regras:
 *
 * - Os formatos de linha vêm dos perfis de linguagem (`ProfileInfo.log_lines`: regex com os grupos
 *   `level`, `context`, `thread`, `logger`, `message`, `time`, `pid`); um reconhecimento genérico do
 *   nível no começo da linha serve de reserva. Padrão vindo do daemon é dado não confiável: tamanho e
 *   quantidade limitados, compilação protegida.
 * - Só SGR padrão (cores ANSI básicas, `dim`, `bold`): o xterm desenha com a paleta do tema. Sem o modo
 *   compacto, o texto visível fica idêntico ao original (link de stack trace e busca continuam valendo).
 * - Linha com sequência ANSI ou outro caractere de controle (`\r` no meio, limpeza de tela) passa
 *   intacta; a que já vem colorida só atualiza o nível herdado pelas linhas seguintes.
 * - Linhas de continuação (stack trace, `Caused by:`, listas indentadas) herdam o nível da última
 *   linha reconhecida. Frame "do projeto": casa com o padrão de stack trace de um perfil e o símbolo
 *   não começa com um prefixo de biblioteca do perfil (`StackFramePattern.library`); ele fica na cor
 *   normal, e os de biblioteca (ou sem arquivo, como `Native Method`) ficam apagados.
 * - Linha comprida: as regex só olham os primeiros `HEAD` caracteres de uma linha maior que
 *   `MAX_PARSE`; o resto segue o estilo da mensagem.
 */

export type Severity = "error" | "warn" | "info" | "debug";

/** Códigos SGR de cada parte (sem o `ESC [` e o `m`). */
export const SGR = {
  level: { error: "1;31", warn: "1;33", info: "32", debug: "2" } satisfies Record<Severity, string>,
  time: "2",
  pid: "2",
  context: "2",
  thread: "2",
  logger: "36",
  errorMessage: "31",
  exception: { error: "1;31", warn: "1;33", info: "1", debug: "1" } satisfies Record<Severity, string>,
  libraryFrame: "2",
  omitted: "2",
} as const;

const SEVERITY: Record<string, Severity> = {
  FATAL: "error", CRITICAL: "error", ERROR: "error", SEVERE: "error",
  WARN: "warn", WARNING: "warn",
  INFO: "info", NOTICE: "info",
  CONFIG: "debug", DEBUG: "debug", FINE: "debug", TRACE: "debug", FINER: "debug", FINEST: "debug",
};

/** Padrão maior que isto, vindo do daemon, é ignorado. */
export const MAX_PATTERN = 1000;
/** Padrões de linha aplicados no máximo. */
export const MAX_PATTERNS = 24;
/** Linhas até este tamanho passam inteiras pelas regex. */
export const MAX_PARSE = 2000;
/** De uma linha maior, só este começo passa pelas regex. */
export const HEAD = 512;
/** Sem o resto da linha por este tempo, o começo sai como está (prompt, barra de progresso). */
export const IDLE_MS = 150;
/** Linha sem fim que passa disto sai como está. */
export const MAX_PENDING = 64 * 1024;

const ESC = "\x1b";
const RESET = `${ESC}[0m`;
const GROUPS = ["time", "level", "pid", "context", "thread", "logger", "message"] as const;
type Group = (typeof GROUPS)[number];

export interface LogPatterns {
  lines: RegExp[];
  frames: FramePattern[];
  /** Prefixos de biblioteca por perfil. */
  library: Map<string, string[]>;
}

export const NO_PATTERNS: LogPatterns = { lines: [], frames: [], library: new Map() };

/**
 * Compila os padrões dos perfis. Com `profileId` conhecido, só os dele; senão, os de todos, sem
 * repetir. Padrão grande demais ou que não compila fica de fora.
 */
export function logPatterns(profiles: ProfileInfo[] | undefined, profileId?: string | null): LogPatterns {
  const all = profiles ?? [];
  const chosen = all.filter((p) => p.id === profileId);
  const source = chosen.length ? chosen : all;
  const seen = new Set<string>();
  const lines: RegExp[] = [];
  for (const profile of source) {
    for (const pattern of profile.log_lines ?? []) {
      if (typeof pattern !== "string" || pattern.length > MAX_PATTERN || seen.has(pattern) || lines.length >= MAX_PATTERNS) continue;
      seen.add(pattern);
      try {
        // `d`: posições dos grupos, para colorir e tirar trechos sem procurar de novo.
        lines.push(new RegExp(pattern, "d"));
      } catch {
        // Padrão inválido: ignorado.
      }
    }
  }
  const library = new Map<string, string[]>();
  for (const profile of source) {
    const prefixes = profile.stack_frame?.library?.filter((p) => typeof p === "string" && p.length > 0 && p.length <= 200);
    if (prefixes?.length) library.set(profile.id, prefixes.slice(0, 500));
  }
  const frames = framePatterns(source.filter((p) => !p.stack_frame || p.stack_frame.pattern.length <= MAX_PATTERN));
  return { lines, frames, library };
}

const LEVEL_WORDS = "TRACE|DEBUG|INFO|NOTICE|WARN(?:ING)?|ERROR|SEVERE|FATAL|CRITICAL|CONFIG|FINE(?:R|ST)?";
// Reserva para logs de outras linguagens: data/hora opcional e o nível, com ou sem colchetes.
const GENERIC = new RegExp(
  String.raw`^(?<time>\[?\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:[.,]\d+)?(?:Z|[+-]\d{2}:?\d{2})?\]?\s+|\d{2}:\d{2}:\d{2}(?:[.,]\d+)?\s+)?(?<level>\[(?:${LEVEL_WORDS})\]|(?:${LEVEL_WORDS}))(?=[\s:|,-]|$)`,
  "d",
);
const CONTROL = /[\x00-\x08\x0b-\x1f\x7f]/;
const ANSI = /\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])/g;
const FRAME_LINE = /^\s+at\s/;
const OMITTED = /^\s*\.\.\. \d+ (?:more|common frames omitted)/;
const CAUSE = /^\s*(?:Caused by|Suppressed|Wrapped by):/;
const EXCEPTION = /^(?:Exception in thread |(?:[a-z_$][\w$]*\.)+[A-Z][\w$]*(?::\s|:?$))/;
const UUID = /[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}/g;
const EMPTY_CONTEXT = /^[\s()[\]:/|-]*$/;

export interface FormatOptions {
  color: boolean;
  compact: boolean;
}

/** O que passa de uma linha para a seguinte: o nível da última linha reconhecida. */
export interface LineState {
  severity?: Severity;
}

const paint = (on: boolean, code: string, text: string) => (on && code && text ? `${ESC}[${code}m${text}${RESET}` : text);

function severityOf(level: string | undefined): Severity | undefined {
  return level ? SEVERITY[level.replace(/[[\]]/g, "").toUpperCase()] : undefined;
}

/** Remove as sequências ANSI (para conferir o texto visível). */
export const stripAnsi = (text: string) => text.replace(ANSI, "");

/**
 * Formata uma linha sem a quebra (`\r` final já tirado). Atualiza `state` quando reconhece o nível.
 */
export function formatLine(line: string, patterns: LogPatterns, options: FormatOptions, state: LineState): string {
  if (line.includes(ESC)) {
    // Já colorida: fica como veio, mas o nível vale para as continuações.
    if (line.length <= MAX_PARSE) {
      const plain = stripAnsi(line);
      const severity = matchHeader(plain.slice(0, HEAD), patterns)?.severity;
      if (severity) state.severity = severity;
    }
    return line;
  }
  if (CONTROL.test(line) || line.length === 0) return line;
  const long = line.length > MAX_PARSE;
  const head = long ? line.slice(0, HEAD) : line;
  const tail = long ? line.slice(HEAD) : "";
  const header = matchHeader(head, patterns);
  if (header) {
    state.severity = header.severity;
    return renderHeader(head, tail, header, options);
  }
  return renderContinuation(line, head, patterns, options, state);
}

interface Header {
  severity: Severity;
  match: RegExpExecArray;
}

function matchHeader(text: string, patterns: LogPatterns): Header | null {
  for (const regex of patterns.lines) {
    regex.lastIndex = 0;
    const match = regex.exec(text);
    const severity = severityOf(match?.groups?.level);
    if (match && severity) return { severity, match };
  }
  const match = GENERIC.exec(text);
  const severity = severityOf(match?.groups?.level);
  return match && severity ? { severity, match } : null;
}

function renderHeader(head: string, tail: string, { severity, match }: Header, options: FormatOptions): string {
  const { color, compact } = options;
  const indices = match.indices?.groups ?? {};
  const spans = GROUPS.flatMap((name) => {
    const at = indices[name];
    return at && at[1] > at[0] ? [{ name, start: at[0], end: at[1] }] : [];
  }).sort((a, b) => a.start - b.start);
  const messageCode = severity === "error" ? SGR.errorMessage : "";
  let out = "";
  let pos = 0;
  for (const span of spans) {
    if (span.start < pos) continue;
    out += head.slice(pos, span.start);
    const text = head.slice(span.start, span.end);
    pos = span.end;
    if (compact && span.name === "thread") {
      pos = skipSpaces(head, pos);
      continue;
    }
    if (compact && span.name === "context") {
      if (EMPTY_CONTEXT.test(text)) {
        pos = skipSpaces(head, pos);
        continue;
      }
      out += paint(color, SGR.context, text.replace(UUID, (uuid) => uuid.slice(0, 8)));
      continue;
    }
    out += paint(color, codeOf(span.name, severity, messageCode), text);
  }
  // O que sobra é mensagem: o resto depois do nível no genérico, ou o trecho além do analisado numa
  // linha comprida.
  return out + paint(color, messageCode, head.slice(pos) + tail);
}

function codeOf(name: Group, severity: Severity, messageCode: string): string {
  if (name === "level") return SGR.level[severity];
  if (name === "message") return messageCode;
  return SGR[name];
}

function skipSpaces(text: string, pos: number) {
  while (pos < text.length && (text[pos] === " " || text[pos] === "\t")) pos++;
  return pos;
}

function renderContinuation(line: string, head: string, patterns: LogPatterns, options: FormatOptions, state: LineState): string {
  const severity = state.severity;
  if (!severity) return line;
  const { color } = options;
  if (FRAME_LINE.test(head)) return paint(color, isProjectFrame(head, patterns) ? "" : SGR.libraryFrame, line);
  if (OMITTED.test(head)) return paint(color, SGR.omitted, line);
  if (CAUSE.test(head) || EXCEPTION.test(head)) return paint(color, SGR.exception[severity], line);
  return paint(color, severity === "error" ? SGR.errorMessage : "", line);
}

function isProjectFrame(text: string, patterns: LogPatterns): boolean {
  return findFrames(text, patterns.frames).some((frame) => {
    const library = patterns.library.get(frame.profile) ?? [];
    return !library.some((prefix) => frame.symbol.startsWith(prefix));
  });
}

/**
 * Transformador do fluxo: decodifica UTF-8 aos pedaços, junta as linhas partidas e entrega o texto
 * formatado a `sink`. Linha sem fim por `IDLE_MS` sai como está, e o resto dela também.
 */
export class LogFormatter {
  private decoder = new TextDecoder();
  private pending = "";
  /** O começo da linha atual já saiu sem formatar: o resto dela também sai assim. */
  private raw = false;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private state: LineState = {};

  constructor(
    private readonly sink: (text: string) => void,
    private readonly options: FormatOptions & { patterns: () => LogPatterns; idleMs?: number },
  ) {}

  write(chunk: Uint8Array | string) {
    const text = typeof chunk === "string" ? chunk : this.decoder.decode(chunk, { stream: true });
    if (!text) return;
    const patterns = this.options.patterns();
    let out = "";
    let start = 0;
    for (let nl = text.indexOf("\n"); nl !== -1; nl = text.indexOf("\n", start)) {
      const piece = text.slice(start, nl);
      if (this.raw) {
        out += `${piece}\n`;
        this.raw = false;
      } else {
        out += `${this.line(this.pending + piece, patterns)}\n`;
        this.pending = "";
      }
      start = nl + 1;
    }
    // O tempo limite é da linha atual: o que estava correndo era de uma que já terminou.
    if (start > 0) this.stopTimer();
    const rest = text.slice(start);
    if (rest) {
      if (this.raw) out += rest;
      else {
        this.pending += rest;
        if (this.pending.length > MAX_PENDING) {
          out += this.pending;
          this.pending = "";
          this.raw = true;
        }
      }
    }
    if (!this.pending) this.stopTimer();
    else if (this.timer === undefined) this.timer = setTimeout(() => this.release(), this.options.idleMs ?? IDLE_MS);
    if (out) this.sink(out);
  }

  /** Entrega o que estiver esperando o fim da linha (fim do fluxo). */
  flush() {
    const text = this.decoder.decode();
    if (text) this.write(text);
    this.release();
  }

  /** Recomeço do fluxo (o daemon reenvia o scrollback a cada conexão). */
  reset() {
    this.stopTimer();
    this.decoder = new TextDecoder();
    this.pending = "";
    this.raw = false;
    this.state = {};
  }

  dispose() {
    this.stopTimer();
  }

  private release() {
    this.stopTimer();
    if (!this.pending) return;
    const text = this.pending;
    this.pending = "";
    this.raw = true;
    this.sink(text);
  }

  private stopTimer() {
    if (this.timer !== undefined) clearTimeout(this.timer);
    this.timer = undefined;
  }

  private line(line: string, patterns: LogPatterns) {
    const cr = line.endsWith("\r");
    const body = cr ? line.slice(0, -1) : line;
    return formatLine(body, patterns, this.options, this.state) + (cr ? "\r" : "");
  }
}
