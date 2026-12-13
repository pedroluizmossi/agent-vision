import { join } from "node:path";
import { run, PluginError } from "./av-plugin-sdk.ts";
import { Agenda, reference } from "./database.ts";
import { render } from "./views.ts";
import { catalog, invoke } from "./tools.ts";

let db: Agenda;
void run({
  initialize(_, init) {
    db = new Agenda(join(init.data_dir, "todo.db"));
    return { name: "My TODO" };
  },
  panel(ctx, request, screen) {
    if (request.surface) {
      // Os menus de projeto, arquivo e sessão não têm ação do My TODO: caem em contexto inválido.
      const expected: Partial<Record<string, string>> = { dashboard: "today", chat: "conversation", message: "frommessage" };
      if (request.id !== expected[request.surface] || screen !== (request.surface !== "message"))
        throw PluginError.invalidParams("Contexto inválido.");
    } else if (!(screen ? request.id === "agenda" : ["capture", "pending", "review"].includes(request.id))) {
      throw PluginError.invalidParams("Ação desconhecida.");
    }
    if (request.id === "review" && !reference(request.task_id ?? "")) throw PluginError.invalidParams("Tarefa inválida.");
    return render(db, ctx.config, request);
  },
  tools(ctx) { return { tools: catalog(ctx.config) }; },
  callTool(ctx, name, args, context) { return invoke(db, ctx.config, name, args, context); },
  changes(ctx, batch) {
    if (ctx.config.auto_complete !== true) return;
    for (const change of batch.changes) {
      if (change.to_status === "completed" || change.to_status === "review") db.finish(change.task_id, change.seq);
    }
  },
  shutdown() { db.close(); },
});
