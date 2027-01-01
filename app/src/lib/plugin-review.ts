// O plugin que um agent instalou pelo `av plugin install` e espera o usuário ligar.
//
// A `av` escreve a marca quando roda dentro de uma tarefa (`crates/cli/src/plugin.rs`). Ela só diz qual plugin: o cartão mostra o que o
// daemon tem instalado, então uma saída forjada não muda o que a pessoa revisa.
const MARK = /^agent-vision:plugin-review ([a-z0-9][a-z0-9-]{0,63})\s*$/gm;

/** O id na saída de um comando; o último, se houver mais de um. */
export function pluginToReview(output: unknown): string | null {
  if (typeof output !== "string" || !output.includes("agent-vision:plugin-review")) return null;
  return [...output.matchAll(MARK)].at(-1)?.[1] ?? null;
}
