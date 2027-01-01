// A linha da tela atual que o app põe no fim da mensagem ao Assistente (`help.screen.*`, ADR 0104). O agent a recebe inteira, com
// o id; a conversa a tira do texto e a mostra à parte. Reconhecer o texto, em vez de gravar a tela no evento, vale também para as
// mensagens antigas, e o que vai à CLI não muda. Só conta a última linha, sozinha depois de uma linha em branco e no formato exato.
export interface ScreenLine {
  kind: "task" | "project" | "screen";
  /** O nome que o usuário via. */
  label: string;
  /** O id da conversa ou do projeto, ou o caminho da tela. */
  target: string;
  /** A linha como vai ao agent. */
  line: string;
}

const ENTITY = /^\[(?:Tela atual: (?:(conversa)|projeto)|Current screen: (?:(conversation)|project)) “([^“”"[\]\n]*)”, id ([\w-]+)\]$/;
const PAGE = /^\[(?:Tela atual|Current screen): ([^“”"[\]\n]+) \((\/[^\s()[\]]*)\)\]$/;

/** Separa a mensagem (sem o bloco dos comandos) da linha da tela. */
export function splitScreen(message: string): { text: string; screen: ScreenLine | null } {
  const body = message.trimEnd();
  const at = body.lastIndexOf("\n") + 1;
  const line = body.slice(at);
  if (at === 0 || body.slice(0, at).endsWith("\n\n")) {
    const text = body.slice(0, Math.max(at - 2, 0));
    const entity = ENTITY.exec(line);
    if (entity) return { text, screen: { kind: entity[1] || entity[2] ? "task" : "project", label: entity[3]!.trim(), target: entity[4]!, line } };
    const page = PAGE.exec(line);
    if (page) return { text, screen: { kind: "screen", label: page[1]!, target: page[2]!, line } };
  }
  return { text: message, screen: null };
}

export const withScreen = (text: string, line: string) => `${text}\n\n${line}`;
