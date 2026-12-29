import { text, toolError, type Config, type Tool, type ToolContext } from "./av-plugin-sdk.ts";
import { Agenda, day, Invalid, priorities, views, type View, type Values } from "./database.ts";
import { fields } from "./views.ts";

const string = { type: "string" };
const id = { type: "integer", minimum: 1 };
const paging = { page: id };
const editable = {
  title: string, description: string, category: string, tags: string,
  priority: { ...string, enum: Object.keys(priorities) },
  due: { ...string, description: "Data local AAAA-MM-DD ou vazio para limpar" },
  clock: { ...string, description: "Horário local HH:MM ou vazio" },
};
function tool(name: string, description: string, properties: object, required: string[] = []): Tool {
  return { name, description, inputSchema: { type: "object", properties, required, additionalProperties: false } };
}
const readers = [
  tool("list", "Lista TODOs pessoais por visão, 20 por página. Padrão pendentes.", { ...paging, view: { ...string, enum: Object.keys(views) } }),
  tool("today", "Consulta TODOs que vencem hoje.", paging),
  tool("search", "Pesquisa título, descrição, categoria e tags dos TODOs.", { ...paging, query: string }, ["query"]),
];
const writers = [
  tool("create", "Cria um TODO pessoal. O prazo padrão é hoje.", editable, ["title"]),
  tool("update", "Altera os campos informados de um TODO pessoal.", { id, ...editable }, ["id"]),
  tool("complete", "Conclui um TODO pessoal.", { id }, ["id"]),
];

export function catalog(config: Config) {
  if (config.allow_read !== true) return [];
  return config.allow_write === true ? [...readers, ...writers] : readers;
}

export function invoke(db: Agenda, global: Config, name: string, args: Record<string, unknown>, context: ToolContext, now = new Date()) {
  // A configuração do projeto (em `context.config`) se sobrepõe à global.
  const config: Config = { ...global, ...(context.config ?? {}) };
  const spec = catalog(config).find((tool) => tool.name === name);
  const write = writers.some((tool) => tool.name === name);
  if (!spec || context.config?.allow_read === false || (write &&
    (context.config?.allow_write === false || !["edit", "full"].includes(context.autonomy ?? "")))) {
    return toolError("Acesso aos TODOs não autorizado.");
  }
  const schema = spec.inputSchema;
  if (!args || typeof args !== "object" || Array.isArray(args) ||
    (schema.required as string[]).some((key) => !Object.hasOwn(args, key)) ||
    Object.entries(args).some(([key, value]) => !Object.hasOwn(schema.properties as object, key) ||
      (key === "id" || key === "page" ? !Number.isSafeInteger(value) || Number(value) < 1 :
        typeof value !== "string" || value.length > 1024))) return toolError("Argumentos inválidos.");
  const today = day(now);
  try {
    if (!write) {
      const view = name === "today" ? "today" : name === "search" ? "all" : args.view ?? "pending";
      if (typeof view !== "string" || !Object.hasOwn(views, view)) return toolError("Visão inválida.");
      const result = db.list({ view: view as View, query: String(args.query ?? ""), page: Number(args.page ?? 1) - 1 },
        today, true, now.toTimeString().slice(0, 5));
      return text(JSON.stringify({ today, total: result.total, page: result.page + 1, pages: result.pages, items: result.rows.map(publicItem) }));
    }
    const values = Object.fromEntries(Object.entries(args).filter(([key]) => key !== "id")) as Values;
    if (name === "create") {
      const row = db.save({ priority: String(config.priority ?? "normal"), due: today, ...values });
      return text(JSON.stringify(publicItem(row)));
    }
    // Sem prazo não há horário: quem limpa a data não precisa limpar os dois.
    if (values.due === "") values.clock ??= "";
    const row = db.get(Number(args.id));
    if (name === "complete") db.check(row.id, true);
    else db.save({ ...fields(row), ...values }, row.id);
    return text(JSON.stringify(publicItem(db.get(row.id))));
  } catch (error) {
    return toolError(error instanceof Invalid ? error.message : "Não foi possível acessar o TODO.");
  }
}

function publicItem(row: ReturnType<Agenda["get"]>) {
  const { project: _, ...values } = fields(row);
  return { ...values, id: row.id, done: !!row.done };
}
