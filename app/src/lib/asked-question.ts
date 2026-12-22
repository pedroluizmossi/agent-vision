import type { Task } from "@/api";

/** A pergunta com que o agent terminou o turno (`Task.asking`), separada para virar botões. */
export interface AskedQuestion {
  question: string;
  options: { letter: string; label: string; recommended: boolean }[];
  /** O que o agent escreveu depois das opções. */
  details: string;
}

const HEAD = /^[\s#>*_]*(?:pergunta|question):[\s*_]*/i;
const OPTION = /^\s*(?:[-*•]\s+)?(?:\*\*|__)?([A-H])[).:](?:\*\*|__)?\s+(\S.*)$/;
/** "(recomendada)", também com a condição que o modelo às vezes põe junto: "(recomendada, se for o uso principal)". */
const RECOMMENDED = /\s*[([](?:recomendad[ao]|recomendo|recommended)\b[\s,;:–—-]*([^)\]]*)[)\]]/i;

const plain = (text: string) => text.replace(/\*\*|__|`/g, "").trim();
const sentence = (text: string) => text.charAt(0).toLocaleUpperCase() + text.slice(1);

/**
 * Lê o formato que o daemon ensina (`USER_GUIDE`, em `adapters/mod.rs`): `Pergunta: ...` e uma linha por opção (`- A) ...`).
 * Sem pelo menos duas opções em ordem, a pergunta fica só com a resposta escrita. `null` quando o texto não é uma pergunta.
 */
export function askedQuestion(text: string | null | undefined): AskedQuestion | null {
  if (!text || !HEAD.test(text)) return null;
  const lines = text.replace(HEAD, "").split("\n");
  const first = lines.findIndex((line) => OPTION.exec(line)?.[1] === "A");
  const options: AskedQuestion["options"] = [];
  let end = first;
  for (let i = first; first >= 0 && i < lines.length; i++) {
    const match = OPTION.exec(lines[i]!);
    if (match && match[1] === String.fromCharCode(65 + options.length)) {
      options.push({ letter: match[1], label: plain(match[2]!.replace(RECOMMENDED, (_, why: string) => (why.trim() ? ` (${why.trim()})` : ""))), recommended: RECOMMENDED.test(match[2]!) });
      end = i + 1;
    } else if (lines[i]!.trim()) break;
  }
  if (options.length < 2) {
    const blank = lines.findIndex((line, i) => i > 0 && !line.trim());
    const cut = blank < 0 ? lines.length : blank;
    return { question: sentence(plain(lines.slice(0, cut).join(" "))), options: [], details: lines.slice(cut).join("\n").trim() };
  }
  return { question: sentence(plain(lines.slice(0, first).join(" "))), options, details: lines.slice(end).join("\n").trim() };
}

/** A pergunta que o usuário pode responder daqui: a de subtarefa é de quem a delegou. */
export function questionForUser(task: Pick<Task, "asking" | "parent_id" | "summary">): AskedQuestion | null {
  return task.asking && !task.parent_id ? askedQuestion(task.summary) : null;
}

/** A opção como mensagem para o agent, que lê a letra e o texto dela. */
export const optionAnswer = (option: AskedQuestion["options"][number]) => `${option.letter}) ${option.label}`;
