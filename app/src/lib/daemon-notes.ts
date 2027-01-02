// Os textos que o daemon escreve no lugar do usuário (`assistant::outcome_message` e `manager/questions.rs`).

export type DaemonNote = "approved" | "approvedFailed" | "denied" | "expired" | "answer" | "ignored" | "resumed" | "notice";

// A ordem importa: as duas últimas pegam qualquer outro aviso, para uma frase nova do daemon não aparecer como do usuário (o core
// segue a mesma regra, em `comms::by_daemon`).
const NOTES: readonly [DaemonNote, RegExp][] = [
  ["approved", /^\[agent-vision\] O usuário aprovou: (.+?)\.?(?:\n|$)/],
  ["approvedFailed", /^\[agent-vision\] O usuário aprovou, mas a execução falhou: (.+?)\.?(?:\n|$)/],
  ["denied", /^\[agent-vision\] O usuário recusou: (.+?)\.(?: Não tente de novo sem ele pedir\.)?(?:\n|$)/],
  ["ignored", /^\[agent-vision\] O usuário ignorou a pergunta #\d+: (.+?)(?:\n|$)/],
  ["expired", /^\[agent-vision\] O pedido (?:venceu sem resposta do usuário|deixou de valer): (.+?)\.?(?:\n|$)/],
  ["approved", /^\[agent-vision\] O usuário aprovou (o plano desta conversa)\./],
  // `RESUME_MESSAGE`, `LIMIT_MESSAGE` e `resume.message`, do botão do app: a mensagem inteira.
  ["resumed", /^(A execução anterior foi interrompida) \(o orquestrador reiniciou\)\. Continue de onde parou\.$/],
  ["resumed", /^(The previous run was interrupted) \(the orchestrator restarted\)\. Continue from where you stopped\.$/],
  ["resumed", /^\[agent-vision\] (O limite de uso do plano renovou)\. Continue de onde parou\.$/],
  ["notice", /^\[Aviso do agent-vision, não é uma mensagem do usuário\]\s*(.+?)(?:\.\s|\.?\n|\.?$)/],
  ["notice", /^\[agent-vision\] (.+?)(?:\.\s|\.?\n|\.?$)/],
];

const ANSWER = /^Resposta à pergunta #\d+ \("/;
const CLOSE = '"): ';

/** Aspas e parênteses fechados: sinal de que a pergunta acaba ali, e não no meio de um trecho entre aspas dela. */
function balanced(text: string): boolean {
  let open = 0;
  for (const c of text) {
    if (c === "(") open++;
    else if (c === ")" && --open < 0) return false;
  }
  return open === 0 && text.split('"').length % 2 === 1;
}

/** A pergunta e a resposta. A pergunta também pode ter `"): `: vale o primeiro fim que a deixa com aspas e parênteses fechados. */
function answerOf(text: string): { question: string; text: string } | null {
  const start = ANSWER.exec(text)?.[0].length;
  if (!start) return null;
  const ends: number[] = [];
  for (let at = text.indexOf(CLOSE, start); at >= 0; at = text.indexOf(CLOSE, at + 1)) ends.push(at);
  const end = ends.find((at) => balanced(text.slice(start, at))) ?? ends[0];
  if (end === undefined) return null;
  const answer = text.slice(end + CLOSE.length);
  if (!answer) return null;
  // A opção escolhida vem numa linha só, com a letra; uma resposta escrita em lista ("A) ...\nB) ...") fica inteira.
  return { question: text.slice(start, end), text: answer.includes("\n") ? answer : answer.replace(/^[A-F]\) (?=\S)/, "") };
}

/** O que o clique do usuário decidiu e sobre o quê; `null` numa mensagem que ele escreveu. */
export function daemonNote(text: string): { note: DaemonNote; text: string; question?: string } | null {
  const answer = answerOf(text);
  if (answer) return { note: "answer", ...answer };
  for (const [note, pattern] of NOTES) {
    const found = pattern.exec(text)?.[1];
    if (found) return { note, text: found };
  }
  return null;
}
