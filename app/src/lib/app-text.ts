// O que o app e o daemon juntam ao pedido do usuário antes de mandá-lo ao agent: as referências do `@`, as regras do planejamento com
// agents e a conversa que acompanha o pedido a um bot. A conversa mostra só o pedido, e cada parte fica à parte, fechada. Reconhecer o
// texto, em vez de gravar as partes no evento, vale também para as mensagens antigas, e o que vai à CLI não muda.
import type { Task } from "@/api";
import { ASSISTANT_ASKED, ASSISTANT_ROLE } from "./assistant";
import { splitContext } from "./context-data";
import { WORKFLOW_NAME_META, WORKFLOW_RUN_META } from "./workflows";

/** O começo de `orch.template`, nos dois idiomas. Mudou a primeira frase dele? Acrescente a nova e mantenha estas. */
export const PLAN_OPENINGS = ["Propose an isolated plan for my approval.", "Proponha um plano isolado para minha aprovação."];
/** O começo de `profileInstruction` (`orchestration.ts`). */
const PROFILE = /^Perfil de orquestração escolhido: "(.+?)" \(id: [^)\n]+\)\./;
/** `conversation_context` em `crates/core/src/bots/mod.rs`. */
const BOT_CONTEXT = "\n\n---\n\nContexto da conversa que fez o pedido (as últimas mensagens, como referência; o pedido é o que vem acima):\n\n";

export interface AppText {
  /** O que o usuário escreveu. */
  text: string;
  references: string[];
  /** As regras do planejamento com agents e o nome do perfil escolhido. */
  plan: { profile: string | null; text: string } | null;
  /** As últimas mensagens da conversa de onde o usuário chamou o bot. */
  conversation: string | null;
}

function splitPlan(text: string): Pick<AppText, "text" | "plan"> {
  // Só um parágrafo que começa exatamente assim: citar a frase no meio de um pedido não o corta.
  for (let at = 0; at >= 0; ) {
    const rest = text.slice(at);
    const profile = PROFILE.exec(rest)?.[1] ?? null;
    if ((profile !== null && PLAN_OPENINGS.some((line) => rest.includes(`\n\n${line}`))) || PLAN_OPENINGS.some((line) => rest.startsWith(line))) {
      return { text: text.slice(0, at).trimEnd(), plan: { profile, text: rest.trim() } };
    }
    const next = text.indexOf("\n\n", at);
    at = next < 0 ? -1 : next + 2;
  }
  return { text, plan: null };
}

/** Separa a mensagem (sem o bloco dos comandos e sem a linha da tela) do que o app juntou a ela. */
export function splitAppText(message: string): AppText {
  const { text: asked, references } = splitContext(message);
  const at = asked.indexOf(BOT_CONTEXT);
  const conversation = at < 0 ? null : asked.slice(at + BOT_CONTEXT.length).trim();
  return { ...splitPlan(at < 0 ? asked : asked.slice(0, at)), references, conversation };
}

/** Quem escreveu o pedido que abriu uma tarefa, quando não foi o usuário. */
export type Opening =
  | { kind: "agent"; parent: string }
  | { kind: "workflow"; run: string; name: string; step: string; review: boolean };

/** `null`: foi o usuário, ou não dá para saber. `text`: a primeira mensagem da conversa. */
export function openingOf(task: Pick<Task, "prompt" | "parent_id" | "meta">, text: string): Opening | null {
  if (text.trim() !== task.prompt?.trim()) return null;
  const meta = task.meta ?? {};
  const run = meta[WORKFLOW_RUN_META];
  if (run) return { kind: "workflow", run, name: meta[WORKFLOW_NAME_META] ?? "", step: meta["workflow-run.step"] ?? "", review: meta["workflow-run.review"] != null };
  // O `@bot` e o `@assistente` do usuário também abrem uma subtarefa, e o daemon não grava quem pediu.
  if (!task.parent_id || meta["bot.id"] || meta[ASSISTANT_ROLE] || meta[ASSISTANT_ASKED] != null) return null;
  return { kind: "agent", parent: task.parent_id };
}

/** O pedido de um passo em trechos: o que o autor do workflow escreveu e os dados que entraram no lugar das referências. */
export function splitData(text: string): { data: boolean; text: string }[] {
  return text.split(/(<data>[\s\S]*?<\/data>)/).flatMap((part) => {
    const inner = /^<data>([\s\S]*)<\/data>$/.exec(part)?.[1]?.trim();
    if (inner === undefined) return part.trim() ? [{ data: false, text: part }] : [];
    return [{ data: true, text: inner.replaceAll("<\\/data>", "</data>") }];
  }).reduce<{ data: boolean; text: string }[]>((out, part) => {
    // Um valor curto (o número de um PR) é parte da frase.
    const short = part.data && part.text.length <= 80 && !/[\n{[]/.test(part.text);
    const last = out.at(-1);
    if (last && !last.data && (short || !part.data)) last.text += part.text;
    else out.push(short ? { data: false, text: part.text } : part);
    return out;
  }, []);
}
