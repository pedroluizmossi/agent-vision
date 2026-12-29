import { useEffect, useState } from "react";
import { api, type Service } from "@/api";
import { runKey } from "@/lib/services";

/**
 * O serviço no mural ao vivo: as últimas linhas do log, lidas do mesmo WebSocket da janela Serviços
 * (scrollback ao conectar, depois a saída ao vivo), sem xterm. Aqui o log vira entradas curtas
 * (nível, logger, mensagem), com o stack trace recolhido na entrada que o causou; as sequências ANSI
 * saem e só o fim fica guardado. O log inteiro, com contexto e thread, fica na janela Serviços.
 */

export type TailLevel = "error" | "warn" | "info" | "debug" | null;

/** Uma entrada do log: a linha com nível e as linhas de continuação dela (stack trace, causa). */
export interface TailEntry {
  /** Posição no fluxo desta conexão (chave estável na lista). */
  n: number;
  level: TailLevel;
  /** O nível como veio no log (`INFO`, `WARN`...), ou vazio. */
  label: string;
  /** Nome curto do logger (sem o pacote), ou vazio. */
  logger: string;
  message: string;
  /** Primeira linha de continuação (a exceção, em geral). */
  detail: string;
  /** Quantas linhas de continuação vieram depois da entrada. */
  extra: number;
}
export interface Tail {
  entries: TailEntry[];
  /** Linha ainda sem quebra no fim, crua (pode ter uma sequência ANSI pela metade). */
  partial: string;
  next: number;
}

export const EMPTY_TAIL: Tail = { entries: [], partial: "", next: 0 };
const NO_LINES: readonly RegExp[] = [];

/** Quantas entradas o cartão guarda e o tamanho máximo de cada texto. */
export const TAIL_ENTRIES = 200;
const LINE_MAX = 600;
/** Só o começo de uma linha passa pelas regex dos perfis (há linhas de dezenas de KB). */
const PARSE_MAX = 2000;
/** Do scrollback inicial (até 2 MiB) só o fim interessa. */
const REPLAY_MAX = 256 * 1024;

// CSI, OSC (até BEL ou ST) e os escapes de dois caracteres.
const ANSI = /\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])/g;
const CONTROL = /[\x00-\x08\x0b-\x1f\x7f]/g;
// Reserva sem perfil: o nível no começo da linha, com ou sem contador de milissegundos e thread antes.
const LEVEL = /^\s*(?:\d+\s+)?(?:\[[^\]]*\]\s+)?\[?(ERROR|FATAL|CRITICAL|SEVERE|WARN(?:ING)?|INFO|NOTICE|DEBUG|TRACE)\]?(?=[\s:|-]|$)[\s:|-]*/;
// Sem nível próprio: stack trace, causa e a linha da exceção pertencem à entrada anterior.
const CONTINUATION = /^(?:\s+\S|Caused by:|Suppressed:|Exception in thread |(?:[a-z_$][\w$]*\.)+[A-Z][\w$]*(?::\s|:?$))/;

const SEVERITY: Record<string, TailLevel> = {
  FATAL: "error", CRITICAL: "error", ERROR: "error", SEVERE: "error", WARN: "warn", WARNING: "warn", INFO: "info", NOTICE: "info",
  DEBUG: "debug", TRACE: "debug", CONFIG: "debug", FINE: "debug", FINER: "debug", FINEST: "debug",
};

function clean(raw: string): string {
  // Um `\r` no meio é reescrita da mesma linha (barra de progresso): vale o que veio por último.
  const last = raw.slice(raw.lastIndexOf("\r") + 1);
  return last.replace(ANSI, "").replace(CONTROL, "").trimEnd();
}

const clip = (text: string) => text.trim().slice(0, LINE_MAX);
/** `com.x.Classe$Interna` → `Classe$Interna`; um logger já abreviado fica como está. */
const shortLogger = (logger: string) => logger.trim().split(".").pop() ?? "";

type Parsed = Pick<TailEntry, "level" | "label" | "logger" | "message">;

/**
 * Separa nível, logger e mensagem. `patterns` são os formatos dos perfis de linguagem
 * (`logPatterns(...).lines`: grupos `level`, `logger`, `message`); sem eles, só o nível no começo.
 */
export function parseLine(text: string, patterns: readonly RegExp[] = []): Parsed | null {
  const head = text.slice(0, PARSE_MAX);
  for (const pattern of patterns) {
    const groups = pattern.exec(head)?.groups;
    if (!groups?.level) continue;
    const label = groups.level.toUpperCase();
    return { level: SEVERITY[label] ?? null, label, logger: shortLogger(groups.logger ?? ""), message: clip(groups.message ?? "") };
  }
  const match = LEVEL.exec(head);
  if (!match) return null;
  const label = match[1].toUpperCase();
  return { level: SEVERITY[label] ?? null, label, logger: "", message: clip(head.slice(match[0].length)) };
}

/** Junta um pedaço do fluxo ao fim guardado; linhas vazias não entram. */
export function appendTail(tail: Tail, chunk: string, patterns: readonly RegExp[] = [], limit = TAIL_ENTRIES): Tail {
  const parts = (tail.partial + chunk).split("\n");
  const partial = parts.pop() ?? "";
  if (parts.length === 0) return { ...tail, partial };
  const entries = [...tail.entries];
  let next = tail.next;
  for (const part of parts) {
    const text = clean(part.endsWith("\r") ? part.slice(0, -1) : part);
    if (!text.trim()) continue;
    const parsed = parseLine(text, patterns);
    const previous = entries.at(-1);
    if (!parsed && previous && CONTINUATION.test(text)) {
      entries[entries.length - 1] = { ...previous, detail: previous.detail || clip(text), extra: previous.extra + 1 };
      continue;
    }
    entries.push({ n: next++, level: null, label: "", logger: "", message: clip(text), ...parsed, detail: "", extra: 0 });
  }
  return { entries: entries.slice(-limit), partial, next };
}

/**
 * As entradas do fim do log da execução atual do serviço; recomeça a cada start ou restart.
 * `patterns` precisa ser estável entre renders (trocar de padrões reconecta e relê o scrollback).
 */
export function useServiceTail(service: Pick<Service, "id" | "started_at">, patterns: readonly RegExp[] = NO_LINES): TailEntry[] {
  const key = runKey(service);
  const { id } = service;
  const [state, setState] = useState<{ key: string; tail: Tail }>({ key, tail: EMPTY_TAIL });
  useEffect(() => {
    let disposed = false;
    let exited = false;
    let socket: WebSocket | undefined;
    let retry: ReturnType<typeof setTimeout> | undefined;
    let flush: ReturnType<typeof setTimeout> | undefined;
    let tail = EMPTY_TAIL;
    const publish = () => {
      flush = undefined;
      if (!disposed) setState({ key, tail });
    };
    const connect = () => {
      // Cada conexão reenvia o scrollback: o fim guardado recomeça junto.
      tail = EMPTY_TAIL;
      const decoder = new TextDecoder();
      let first = true;
      const ws = new WebSocket(api.serviceWsUrl(id), api.wsProtocols());
      ws.binaryType = "arraybuffer";
      socket = ws;
      ws.onmessage = (event: MessageEvent) => {
        if (typeof event.data === "string") {
          // Controle: `exit` encerra o fluxo desta execução.
          exited = exited || event.data.includes('"exit"');
          return;
        }
        let bytes = new Uint8Array(event.data as ArrayBuffer);
        // O corte pode cair no meio de uma linha; ela sai incompleta e logo rola para fora.
        if (first && bytes.length > REPLAY_MAX) bytes = bytes.subarray(bytes.length - REPLAY_MAX);
        first = false;
        tail = appendTail(tail, decoder.decode(bytes, { stream: true }), patterns);
        // O log pode vir em rajadas: a tela acompanha em passos curtos.
        flush ??= setTimeout(publish, 150);
      };
      ws.onclose = () => {
        if (!disposed && !exited) retry = setTimeout(connect, 2000);
      };
    };
    connect();
    return () => {
      disposed = true;
      clearTimeout(retry);
      clearTimeout(flush);
      if (socket) socket.onclose = null;
      socket?.close();
    };
  }, [id, key, patterns]);
  return state.key === key ? state.tail.entries : EMPTY_TAIL.entries;
}
