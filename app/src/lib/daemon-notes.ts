// Os textos que o daemon escreve no lugar do usuário (`assistant::outcome_message` e `manager/questions.rs`).

export type DaemonNote = "approved" | "approvedFailed" | "denied" | "expired" | "answer";

const NOTES: readonly [DaemonNote, RegExp][] = [
  ["approved", /^\[agent-vision\] O usuário aprovou: (.+?)\.?(?:\n|$)/],
  ["approvedFailed", /^\[agent-vision\] O usuário aprovou, mas a execução falhou: (.+?)\.?(?:\n|$)/],
  ["denied", /^\[agent-vision\] O usuário recusou: (.+?)\.(?: Não tente de novo sem ele pedir\.)?(?:\n|$)/],
  ["expired", /^\[agent-vision\] O pedido (?:venceu sem resposta do usuário|deixou de valer): (.+?)\.?(?:\n|$)/],
  ["answer", /^Resposta à pergunta #\d+ \("[\s\S]*?"\): ([\s\S]+)/],
];

/** O que o clique do usuário decidiu e sobre o quê; `null` numa mensagem que ele escreveu. */
export function daemonNote(text: string): { note: DaemonNote; text: string } | null {
  for (const [note, pattern] of NOTES) {
    const found = pattern.exec(text)?.[1];
    if (found) return { note, text: found };
  }
  return null;
}
