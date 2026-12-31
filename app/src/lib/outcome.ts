// O que o fim de um pedido aprovado traz (`assistant::outcome_message`), em campos para a tela. O resultado é o que a ferramenta
// devolveu ao agent: quase sempre um objeto JSON, sem formato fixo. O que não dá para ler fica como texto.

export interface Outcome {
  /** O id da tarefa que o resultado cita. Pode ser de outra coisa ou de uma tarefa apagada: quem mostra confere. */
  task: string | null;
  project: string | null;
  agent: string | null;
  status: string | null;
  /** Os outros campos, quando nenhum dos de cima veio. */
  fields: [name: string, value: string][];
  /** A causa da falha, o motivo ou o resultado que não é JSON. */
  text: string;
  /** Os itens da proposta que o usuário editou antes de responder. */
  edited: string[];
}

const UUID = /^[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}$/i;
const EDITED = "\n\nAntes de responder, o usuário editou estes itens da proposta.";

const isRecord = (value: unknown): value is Record<string, unknown> => !!value && typeof value === "object" && !Array.isArray(value);
const uuid = (value: unknown) => (typeof value === "string" && UUID.test(value) ? value : null);
/** O texto de um campo: ele mesmo, ou o nome do que ele descreve. */
const said = (value: unknown): string | null => {
  if (typeof value === "string") return uuid(value) ? null : value.trim() || null;
  if (typeof value === "number") return String(value);
  return isRecord(value) ? said(value.name ?? value.title) : null;
};

function parsed(text: string): unknown {
  try {
    return JSON.parse(text) as unknown;
  } catch {
    return undefined;
  }
}

/** Quem tem nome ou pasta é um projeto, um serviço, um agendamento...; e o que foi apagado não se abre. */
const taskOf = (result: Record<string, unknown>) =>
  uuid(result.task_id) ?? uuid(result.task) ?? (["name", "path", "deleted", "removed"].some((key) => key in result) ? null : uuid(result.id));

export function outcomeOf(message: string): Outcome {
  const out: Outcome = { task: null, project: null, agent: null, status: null, fields: [], text: "", edited: [] };
  const first = message.indexOf("\n\n");
  if (first < 0) return out;
  let body = message.slice(first);
  const cut = body.lastIndexOf(EDITED);
  if (cut >= 0) {
    const items = parsed(body.slice(body.indexOf("\n", cut + 2) + 1));
    if (Array.isArray(items)) {
      out.edited = items.flatMap((item) => (isRecord(item) ? said(item.title) ?? [] : []));
      body = body.slice(0, cut);
    }
  }
  body = body.trim().replace(/^(?:Resultado|Erro|Motivo):\s*/, "");
  const result = parsed(body);
  if (!isRecord(result)) return { ...out, text: typeof result === "string" ? result : body };
  Object.assign(out, { task: taskOf(result), project: said(result.project), agent: said(result.agent), status: said(result.status), text: said(result.error) ?? "" });
  if (!out.project && !out.agent && !out.status) {
    out.fields = Object.entries(result).flatMap(([name, value]) => {
      const text = Array.isArray(value) ? value.flatMap((item) => said(item) ?? []).join(", ") : said(value);
      return text && name !== "error" ? [[name, text] as [string, string]] : [];
    });
  }
  return out;
}

/** O que a linha aberta mostra, para a busca. */
export const outcomeText = (message: string): string => {
  const { project, agent, fields, text, edited } = outcomeOf(message);
  return [project, agent, ...fields.map(([, value]) => value), text, ...edited].filter(Boolean).join("\n");
};
