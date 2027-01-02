// O que o usuário escreveu numa mensagem, sem o que o app e o daemon juntam a ela: o resultado dos comandos, a tela atual, as
// referências, as regras do planejamento, a conversa que vai a um bot e o começo da resposta a uma pergunta.
import { splitCommandResults } from "./command-results";
import { splitAppText } from "./app-text";
import { daemonNote } from "./daemon-notes";
import { splitScreen, withScreen } from "./screen-line";

const screenOf = (message: string) => splitScreen(splitCommandResults(message).text);

/** O texto do usuário; no fim de um pedido aprovado ou recusado, que é do daemon, o assunto dele. */
export function ownText(message: string): string {
  const { text } = splitAppText(screenOf(message).text);
  return daemonNote(text)?.text ?? text;
}

/** O daemon escreveu a mensagem sozinho, depois do clique num pedido. */
export function isDaemonText(message: string): boolean {
  const note = daemonNote(screenOf(message).text)?.note;
  return !!note && note !== "answer";
}

/** O aviso de que o usuário ignorou uma pergunta. */
export const isIgnoredNote = (message: string): boolean => daemonNote(message)?.note === "ignored";

/** A última tela que estas mensagens contaram ao agent. */
export function toldScreen(messages: readonly string[]): string | null {
  for (const message of messages.toReversed()) {
    const { screen } = screenOf(message);
    if (screen) return screen.line;
  }
  return null;
}

/**
 * Mensagens que saem da fila e voltam ao campo, num texto só: sem o resultado dos comandos, que volta à lista de pendentes no
 * daemon, e com uma linha de tela, a última, que o rascunho guarda à parte. A resposta a uma pergunta volta com o começo dela:
 * sem ele, o reenvio não diria ao agent o que foi respondido. As referências voltam por extenso, pelo mesmo motivo.
 */
export function returnedText(messages: readonly string[]): string {
  const text = messages.map((message) => screenOf(message).text).filter((part) => part.trim()).join("\n\n");
  const line = toldScreen(messages);
  return text && line ? withScreen(text, line) : text;
}
