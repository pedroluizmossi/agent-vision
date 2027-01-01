import { tauri } from "@/lib/tauri";

// Conta ao log do app (`app.log`) os erros e as travadas da interface. Só no desktop: no navegador, o console já os mostra.
//
// - O texto de um erro é o dele e o rastro. O que foi lançado sem ser um `Error` não sai por extenso, nem o erro do `JSON.parse`, que
//   cita o texto lido: podem ser dados do usuário.
// - O erro que uma peça espera e trata (`expectsErrors`) não é notícia: um painel do agent malfeito cita o conteúdo dele.
// - O mesmo erro sai uma vez por minuto, com a conta dos repetidos, e há um teto por minuto: um laço não enche o arquivo.

const WINDOW_MS = 60_000;
const MAX_PER_WINDOW = 30;
/** A partir daqui a tela parada conta como travada. */
export const FREEZE_MS = 1_000;

type Kind = "error" | "freeze";
type Send = (kind: Kind, message: string) => void;

/** Avisos do navegador que não são erro de ninguém. */
const HARMLESS = /^ResizeObserver loop/;

export function createReporter(send: Send, now: () => number = Date.now): Send {
  const seen = new Map<string, { at: number; hidden: number }>();
  let start = 0;
  let sent = 0;
  return (kind, message) => {
    const at = now();
    const last = seen.get(message);
    if (last && at - last.at < WINDOW_MS) {
      last.hidden += 1;
      return;
    }
    if (at - start >= WINDOW_MS) {
      start = at;
      sent = 0;
      for (const [text, entry] of seen) if (at - entry.at >= WINDOW_MS * 2) seen.delete(text);
    }
    if (sent >= MAX_PER_WINDOW) return;
    sent += 1;
    seen.set(message, { at, hidden: 0 });
    send(kind, last?.hidden ? `${message}\n(mais ${last.hidden} iguais desde o último aviso)` : message);
  };
}

/** O erro com o rastro e a causa. */
export function describeError(value: unknown, depth = 0): string {
  if (!(value instanceof Error)) return `valor lançado sem ser um erro (${typeof value})`;
  const message = value instanceof SyntaxError && value.message.includes("JSON") ? "JSON inválido" : value.message;
  // O rastro do Chromium repete a mensagem no começo.
  const frames = (value.stack ?? "").split("\n").filter((line) => /^\s+at /.test(line));
  const text = [`${value.name}: ${message}`, ...frames].join("\n");
  return value.cause !== undefined && depth < 3 ? `${text}\ncausa: ${describeError(value.cause, depth + 1)}` : text;
}

interface LongFrame extends PerformanceEntry {
  /** Quanto disso a página ficou mesmo sem responder. */
  blockingDuration?: number;
  scripts?: readonly { duration: number; invoker: string; sourceURL: string; sourceFunctionName: string; sourceCharPosition: number }[];
}

/** Um quadro longo só porque a janela estava escondida não é travada: a página respondia. */
export const isFreeze = (frame: LongFrame) => frame.duration >= FREEZE_MS && (frame.blockingDuration ?? frame.duration) >= FREEZE_MS / 2;

/** Quanto a tela ficou parada e o script que mais pesou. */
export function describeFreeze(frame: LongFrame): string {
  const heaviest = [...(frame.scripts ?? [])].sort((a, b) => b.duration - a.duration)[0];
  const total = `${Math.round(frame.duration)} ms`;
  if (!heaviest) return total;
  const file = heaviest.sourceURL.split(/[?#]/)[0]!.split("/").pop();
  const place = [heaviest.sourceFunctionName, file && `${file}:${heaviest.sourceCharPosition}`].filter(Boolean).join(" em ");
  return `${total}; ${Math.round(heaviest.duration)} ms em ${heaviest.invoker}${place ? ` (${place})` : ""}`;
}

let report: Send = () => {};

/** Um componente que pega os erros dos filhos porque os espera. */
type Expects = { constructor?: { expectsErrors?: boolean } };

/** Um erro que alguém pegou e a janela não vê, como o de uma tela (`main.tsx`). `boundary`: quem pegou. */
export function reportUiError(error: unknown, componentStack?: string | null, boundary?: unknown) {
  if ((boundary as Expects | null | undefined)?.constructor?.expectsErrors) return;
  report("error", [describeError(error), componentStack?.trim()].filter(Boolean).join("\n"));
}

export function installUiLog() {
  const desktop = tauri();
  if (!desktop) return;
  // A tela, sem a busca: o texto procurado não vai para o log.
  const place = () => window.location.hash.slice(1).split("?")[0] || "/";
  const send = (kind: Kind | "ready", message: string) =>
    // Um shell antigo não tem o comando.
    void desktop.core.invoke("ui_report", { kind, message, place: place() }).catch(() => {});
  report = createReporter(send);
  window.addEventListener("error", (e) => {
    if (HARMLESS.test(e.message)) return;
    if (e.error instanceof Error) reportUiError(e.error);
    else report("error", `${e.message} (${e.filename}:${e.lineno}:${e.colno})`);
  });
  window.addEventListener("unhandledrejection", (e) => {
    // Uma leitura cancelada ao sair da tela.
    if ((e.reason as { name?: unknown } | null)?.name === "AbortError") return;
    reportUiError(e.reason);
  });
  if (PerformanceObserver.supportedEntryTypes?.includes("long-animation-frame")) {
    new PerformanceObserver((list) => {
      for (const frame of list.getEntries()) {
        if (isFreeze(frame)) report("freeze", describeFreeze(frame));
      }
    }).observe({ type: "long-animation-frame", buffered: true });
  }
  send("ready", "");
}
