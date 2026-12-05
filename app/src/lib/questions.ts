// As perguntas que o agent faz pelo `AskUserQuestion` (ADR 0030): chegam como um pedido de permissão, e a resposta
// leva o texto de cada pergunta e a escolha. O daemon confere de novo; aqui só se lê o que dá para mostrar.

/** A ferramenta com que o Claude Code pergunta ao usuário (`QUESTION_TOOL` no core). */
export const QUESTION_TOOL = "AskUserQuestion";

export interface QuestionOption {
  label: string;
  description?: string;
}

export interface Question {
  question: string;
  header?: string;
  options: QuestionOption[];
  multiSelect: boolean;
}

const text = (v: unknown): string | undefined => (typeof v === "string" && v.trim() ? v : undefined);

/** As perguntas do `input` de um `AskUserQuestion`, ou `null` se ele não traz nenhuma que dê para mostrar. */
export function questionsOf(input: unknown): Question[] | null {
  const list = (input as { questions?: unknown } | null)?.questions;
  if (!Array.isArray(list)) return null;
  const out: Question[] = [];
  for (const raw of list) {
    const q = raw as Record<string, unknown> | null;
    const question = text(q?.question);
    if (!question || out.some((o) => o.question === question)) continue;
    const options = (Array.isArray(q?.options) ? q.options : [])
      .map((o) => o as Record<string, unknown> | null)
      .flatMap((o) => {
        const label = text(o?.label);
        return label ? [{ label, ...(text(o?.description) ? { description: text(o?.description) } : {}) }] : [];
      });
    out.push({ question, ...(text(q?.header) ? { header: text(q?.header) } : {}), options, multiSelect: q?.multiSelect === true });
  }
  return out.length > 0 ? out : null;
}

/**
 * A resposta de uma pergunta: as opções marcadas (na ordem delas) e o texto escrito em "Outra", juntos por vírgula,
 * como o Claude Code aceita numa escolha múltipla. Vazia quando nada foi escolhido nem escrito.
 */
export function answerOf(question: Question, picked: ReadonlyArray<string>, other: string): string {
  const chosen = question.options.map((o) => o.label).filter((label) => picked.includes(label));
  const written = other.trim();
  return [...chosen, ...(written ? [written] : [])].join(", ");
}
