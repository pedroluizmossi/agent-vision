import type { AgentQuestion } from "@/bindings/core";
import type { Task } from "@/api";

/** Uma pergunta do agent, separada para virar botões. */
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
 * Lê o formato de reserva `Pergunta: ...`, com opções facultativas (`- A) ...`).
 * Sem pelo menos duas opções em ordem, a pergunta fica só com a resposta escrita. O modelo às vezes conta antes o que já
 * fez: aí vale a linha da pergunta seguida das opções, como no daemon (`asks_question`). `null` quando não é uma pergunta.
 */
export function askedQuestion(text: string | null | undefined): AskedQuestion | null {
  if (!text) return null;
  if (HEAD.test(text)) return parse(text);
  const lines = text.split("\n");
  for (let i = 1; i < lines.length; i++) {
    if (!HEAD.test(lines[i]!)) continue;
    const found = parse(lines.slice(i).join("\n"));
    if (found.options.length) return found;
  }
  return null;
}

function parse(text: string): AskedQuestion {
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

/** Uma pergunta que o usuário pode responder. `number`: a que o agent registrou (`question_create`); `null`: o fim do turno. */
export interface UserQuestion {
  number: number | null;
  asked: AskedQuestion;
  /** Por que o agent recomenda a opção marcada. */
  reason?: string;
}

type Asking = {
  asking?: boolean; parent_id?: string | null; summary?: string | null; questions?: AgentQuestion[]; status?: Task["status"]; started_at?: string | null;
};

/** As que o agent registrou e esperam resposta, também com ele trabalhando. As de uma tarefa cancelada não esperam mais. */
export const openQuestions = (task: Asking): AgentQuestion[] =>
  task.status === "cancelled" ? [] : (task.questions ?? []).filter((q) => q.state === "open");

/** Terminou o turno perguntando, ou deixou alguma pergunta aberta. */
export const asksUser = (task: Asking): boolean => !!task.asking || openQuestions(task).length > 0;

const registered = (q: AgentQuestion): UserQuestion => ({
  number: q.number,
  asked: {
    question: q.text,
    options: q.options.map((label, i) => ({ letter: String.fromCharCode(65 + i), label, recommended: q.recommended === String.fromCharCode(65 + i) })),
    details: q.context ?? "",
  },
  reason: q.recommended ? q.reason : undefined,
});

// A resposta final às vezes repete a pergunta registrada e emenda uma explicação.
// Preserve o cartão numerado, que responde pela rota da pergunta e mantém a recomendação.
function repeats(ending: AskedQuestion, open: UserQuestion[]): boolean {
  const normalize = (text: string) => plain(text).toLowerCase().replace(/\s+/g, " ").trim();
  const text = normalize(ending.question);
  const [first, ...rest] = text.split("?");
  if (!first || rest.length > 1) return false;
  return open.some(({ asked }) => {
    if (ending.options.length && (ending.options.length !== asked.options.length ||
      ending.options.some((option, i) => normalize(option.label) !== normalize(asked.options[i]!.label)))) return false;
    const original = normalize(asked.question).replace(/\?$/, "");
    if (first === original) return true;
    // Só aceite uma versão abreviada quando houver uma única pergunta livre e um prefixo longo.
    return open.length === 1 && !asked.options.length && rest.length === 1 && first.split(" ").length >= 6
      && original.startsWith(first + " ");
  });
}

/** As que o usuário ignorou desde que o turno começou: a resposta final que só repete uma delas não a traz de volta (`Task::still_asks`). */
const ignoredNow = ({ questions = [], started_at }: Asking) =>
  questions.filter((q) => q.state === "ignored" && !(started_at && q.ignored_at && Date.parse(q.ignored_at) < Date.parse(started_at)));

/** Tudo o que a tarefa pergunta ao usuário, da mais antiga para a mais nova. A pergunta de subtarefa é de quem a delegou. */
export function questionsForUser(task: Asking): UserQuestion[] {
  if (task.parent_id) return [];
  const ending = task.asking ? askedQuestion(task.summary) : null;
  const questions = openQuestions(task).map(registered);
  if (ending && !repeats(ending, questions) && !ignoredNow(task).some((q) => repeats(ending, [registered(q)]))) questions.push({ number: null, asked: ending });
  return questions;
}

/** O que o usuário escolheu no campo: responder a uma pergunta, ou deixar de lado as abertas até o número `aside`. */
export interface AnswerChoice {
  number?: number;
  aside?: number;
}

/**
 * A pergunta registrada que a próxima mensagem da conversa responde: a escolhida, ou a mais antiga aberta. Uma pergunta
 * nova volta a valer mesmo depois de o usuário deixar as anteriores de lado.
 */
export function answeredByField(questions: readonly UserQuestion[], { number, aside = 0 }: AnswerChoice): (UserQuestion & { number: number }) | undefined {
  const open = questions.filter((q): q is UserQuestion & { number: number } => q.number != null);
  return open.find((q) => q.number === number) ?? open.find((q) => q.number > aside);
}

/** O texto da primeira pergunta, para avisos e listas. */
export const questionText = (task: Asking): string | undefined => questionsForUser(task)[0]?.asked.question;

/** A opção como mensagem para o agent, que lê a letra e o texto dela. */
export const optionAnswer = (option: AskedQuestion["options"][number]) => `${option.letter}) ${option.label}`;
