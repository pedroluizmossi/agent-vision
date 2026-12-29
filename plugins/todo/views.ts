import { createHash } from "node:crypto";
import type { Config, PanelRequest, PluginBlock, PluginChoice } from "./av-plugin-sdk.ts";
import { Agenda, day, reference, Invalid, priorities, views, type Filter, type Todo, type Values, type View } from "./database.ts";

const options = (labels: Record<string, string>) =>
  Object.entries(labels).map(([id, label]) => ({ id, label }));
const button = (id: string, label: string): PluginBlock => ({ type: "button", id, label });
const markdown = (text: string): PluginBlock => ({ type: "markdown", text });
const isView = (v: unknown): v is View => typeof v === "string" && Object.hasOwn(views, v);
const dateLabel = (due: string) => due ? due.split("-").reverse().join("/") : "Sem prazo";
const tabTones = { today: "info", next: "accent", late: "danger", all: "muted", pending: "warning", done: "success" } as const;
const tones = { high: "danger", normal: "warning", low: "success" } as const;
type Panel = { text: string; blocks: PluginBlock[]; badge?: number };

function menu(config: Config): PluginChoice[] {
  return options({
    open: "Detalhes e subtarefas", edit: "Editar", link: "Vincular tarefa",
    ...(config.delegate === true ? { delegate: "Delegar para agent" } : {}),
    tomorrow: "Adiar para amanhã", week: "Adiar 7 dias", date: "Escolher data",
    copy: "Duplicar", remove: "Excluir",
  });
}

function editor(id: string, row: Todo | Values, editing: boolean): PluginBlock {
  return {
    type: "form", id, label: editing ? "Salvar alterações" : "Criar TODO",
    inputs: [
      { id: "title", label: "Título", value: row.title, required: true },
      { id: "description", kind: "textarea", label: "Descrição em Markdown", value: row.description },
      { id: "priority", label: "Prioridade", kind: "select", required: true, options: options(priorities), value: row.priority },
      { id: "due", label: "Vencimento", kind: "date", value: row.due },
      { id: "clock", label: "Horário", kind: "time", value: row.clock },
      { id: "project", label: "Projeto", kind: "project", value: row.project },
      { id: "category", label: "Categoria", value: row.category },
      { id: "tags", label: "Tags separadas por vírgula", value: row.tags },
    ],
  };
}

function inline(id: string, label: string): PluginBlock {
  return { type: "form", inline: true, id, label: "Adicionar", inputs: [{ id: "title", label, required: true }] };
}

function item(row: Todo, today: string, time: string) {
  const due = row.due === today ? "Hoje" : dateLabel(row.due);
  const overdue = row.due && (row.due < today || (row.due === today && row.clock && row.clock < time)) && !row.done;
  const detail = [overdue ? "Atrasado · " + due : due, row.clock, row.category, row.tags].filter(Boolean).join(" · ");
  return { id: String(row.id), label: row.title, checked: !!row.done, detail,
    project: row.project || undefined, task: row.task || undefined };
}

// A janela e a paleta podem mostrar filtros distintos. Só o identificador curto volta nos botões.
const searches = new Map<string, string>();
function suffixOf({ view, page, query }: Filter) {
  const key = query ? createHash("sha256").update(query).digest("hex").slice(0, 12) : "";
  // Reinsere no fim, para a busca em uso não ser a primeira a sair do cache.
  if (query) { searches.delete(key); searches.set(key, query); }
  if (searches.size > 128) searches.delete(searches.keys().next().value!);
  return [view, page, key].join("_");
}

function listing(db: Agenda, filter: Filter, config: Config, now: Date, notice = "", undo?: PluginBlock): Panel {
  const today = day(now);
  const time = now.toTimeString().slice(0, 5);
  const completed = config.completed !== false;
  const { rows, pages, page, total } = db.list(filter, today, completed, time);
  const { pending, finished, total: daily } = db.stats(today);
  const { view, query } = filter;
  const suffix = suffixOf({ ...filter, page });
  const tabs = (Object.keys(views) as View[]).map((id) => ({
    id, label: views[id], tone: tabTones[id], count: id === view ? total : db.count({ ...filter, view: id }, today, completed, time),
  }));
  const blocks: PluginBlock[] = [
    { type: "tabs", id: "tabs_" + suffix, label: "Visualização", value: view, options: tabs },
    { type: "search", id: "search_" + view, label: "Pesquisar TODOs", value: query },
    { type: "progress", label: daily ? `${finished} de ${daily} concluídos hoje` : "Sem vencimentos hoje",
      value: finished, max: daily || 1 },
    inline("quick_" + suffix, "Adicionar para hoje"),
    button("new_" + suffix, "Novo TODO com detalhes"),
  ];
  if (undo) blocks.push(undo);
  if (pages > 1) blocks.push(markdown(`Página ${page + 1} de ${pages}`));
  if (!rows.length) blocks.push(markdown(query ? "Nenhum resultado para esta busca." : "Nenhum TODO nesta visão."));
  for (const id of Object.keys(priorities) as (keyof typeof priorities)[]) {
    const group = rows.filter((row) => row.priority === id);
    if (!group.length) continue;
    blocks.push({ type: "list", id: id + "_" + suffix, tone: tones[id],
      group: "Prioridade " + priorities[id].toLowerCase() + " · " + group.length,
      items: group.map((row) => item(row, today, time)), menu: menu(config) });
  }
  if (page) blocks.push(button("prev_" + suffix, "Página anterior"));
  if (page + 1 < pages) blocks.push(button("next_" + suffix, "Próxima página"));
  return { text: notice, badge: config.badge === false ? undefined : pending, blocks };
}

function details(db: Agenda, row: Todo, rowKey: string, back: PluginBlock): Panel {
  const children = db.children(row.id);
  const blocks: PluginBlock[] = [markdown("## " + row.title + "\n\n" + row.description)];
  if (children.length) blocks.push({
    type: "list", id: "children_" + rowKey, group: `Subtarefas · ${children.filter((c) => c.done).length}/${children.length}`,
    items: children.map((c) => ({ id: String(c.id), label: c.title, checked: !!c.done })),
    menu: options({ remove: "Excluir subtarefa" }),
  });
  if (children.length < 100) blocks.push(inline("child_" + rowKey, "Nova subtarefa"));
  blocks.push(button("edit_" + rowKey, "Editar"), back);
  return { text: [dateLabel(row.due), row.clock, row.category, row.tags, row.task].filter(Boolean).join(" · "), blocks };
}

export function render(db: Agenda, config: Config, request: PanelRequest, now = new Date()): Panel {
  const today = day(now);
  if (request.surface) return compact(db, config, request, now);
  const { interaction } = request;
  const [op, tab, page, key, target] = interaction?.id.split("_") ?? [];
  const values = interaction?.values ?? {};
  const initial = request.id === "pending" ? "pending" : isView(config.view) ? config.view : "today";
  const filter: Filter = {
    view: isView(tab) ? tab : initial, query: searches.get(key) ?? "",
    page: /^\d{1,9}$/.test(page) ? Number(page) : 0,
  };
  const list = (notice = "", undo?: PluginBlock) => listing(db, filter, config, now, notice, undo);
  const suffix = suffixOf(filter);
  const back = button("back_" + suffix, "Voltar à lista");
  const task = request.id === "review" ? request.task_id ?? "" : "";
  const defaults = { title: task ? "Revisar tarefa " + task.slice(0, 8) : "", due: today, priority: String(config.priority ?? "normal") };
  if (op === "new" || (!interaction && (request.id === "capture" || request.id === "review"))) {
    return { text: task ? "Tarefa vinculada · " + task : "Novo TODO", blocks: [editor("save_" + suffix, defaults, false), back] };
  }
  if (!interaction || op === "back") return list();
  if (op === "tabs" && isView(values.value)) {
    filter.view = values.value;
    filter.page = 0;
    return list();
  }
  if (op === "search") {
    filter.query = values.query?.trim().slice(0, 256) ?? "";
    filter.page = 0;
    return list();
  }
  if (op === "prev" || op === "next") {
    filter.page = Math.max(0, filter.page + (op === "next" ? 1 : -1));
    return list();
  }
  try {
    if (op === "quick" || op === "save") {
      const row = db.save(op === "quick" ? { ...defaults, title: values.title } : values, target ? Number(target) : undefined, task);
      if (request.id === "capture" || request.id === "review") {
        return { text: "TODO salvo · " + row.title, blocks: [button("new_" + suffix, "Criar outro"), back] };
      }
      return list("TODO salvo · " + row.title);
    }
    if (op === "restore") {
      const restored = db.restore(Number(target));
      if (restored.parent) return details(db, db.get(restored.parent), suffix + "_" + restored.parent, back);
      return list("TODO restaurado.");
    }
    const row = db.get(Number(target ?? values.item));
    const rowKey = suffix + "_" + row.id;
    if (op === "delete") {
      db.remove(row.id);
      return list("TODO excluído.", button("restore_" + rowKey, "Desfazer exclusão"));
    }
    if (op === "child" || op === "children") {
      if (op === "child") {
        if (db.children(row.id).length >= 100) throw new Invalid("Limite de 100 subtarefas.");
        db.save({ title: values.title, priority: row.priority }, undefined, "", row.id);
      } else {
        const child = db.get(Number(values.item));
        if (child.parent !== row.id) throw new Invalid("Subtarefa inválida.");
        if (values.action === "remove") {
          db.remove(child.id);
          const panel = details(db, row, rowKey, back);
          panel.blocks.push(button("restore_" + suffix + "_" + child.id, "Desfazer exclusão"));
          return panel;
        }
        if (["true", "false"].includes(values.checked)) db.check(child.id, values.checked === "true");
      }
      return details(db, row, rowKey, back);
    }
    if (op === "linked" || (op === "delegated" && config.delegate === true)) {
      db.link(row.id, values.task ?? "");
      return list("Vínculo atualizado.");
    }
    if (op === "reschedule") {
      db.save({ ...fields(row), due: values.due, clock: values.clock }, row.id);
      db.check(row.id, false);
      return list("Vencimento atualizado.");
    }
    if (op === "undo") {
      db.check(row.id, false);
      return list();
    }
    if (op === "edit" || values.action === "edit") {
      return { text: "Editar TODO", blocks: [editor("save_" + rowKey, row, true), back] };
    }
    if (!Object.hasOwn(priorities, op)) return list();
    switch (values.action) {
      case "open": return details(db, row, rowKey, back);
      case "link": return { text: row.title, blocks: [
        { type: "form", id: "linked_" + rowKey, label: "Salvar vínculo",
          inputs: [{ kind: "task", id: "task", label: "Tarefa", value: row.task }] }, back] };
      case "delegate":
        if (config.delegate !== true) throw new Invalid("Delegação desativada.");
        return { text: row.title, blocks: [
          { type: "delegate", id: "delegated_" + rowKey, prompt: [row.title, row.description].filter(Boolean).join("\n\n"),
            project: row.project || undefined }, back] };
      case "date": return { text: row.title, blocks: [
        { type: "form", id: "reschedule_" + rowKey, label: "Adiar", inputs: [
          { kind: "date", id: "due", label: "Data", value: row.due, required: true },
          { kind: "time", id: "clock", label: "Horário", value: row.clock },
        ] }, back] };
      case "remove": return { text: "Excluir “" + row.title + "”?", blocks: [button("delete_" + rowKey, "Confirmar exclusão"), back] };
      case "tomorrow":
      case "week":
        db.postpone(row.id, now, values.action === "week" ? 7 : 1);
        return list("TODO adiado.");
      case "copy": {
        const copy = db.save(fields(row));
        for (const child of db.children(row.id)) db.save(fields(child), undefined, "", copy.id);
        return list("TODO duplicado.");
      }
    }
    if (["true", "false"].includes(values.checked)) {
      db.check(row.id, values.checked === "true");
      if (values.checked === "true") return list("TODO concluído.", button("undo_" + rowKey, "Desfazer conclusão"));
    }
    return list();
  } catch (error) {
    if (!(error instanceof Invalid)) throw error;
    // O que foi escrito volta num formulário. O campo rápido só tem o título: ele abre com o resto preenchido.
    const form = op === "save" ? editor(interaction.id, values, !!target)
      : op === "quick" ? editor("save_" + suffix, { ...defaults, title: values.title }, false) : undefined;
    return { text: error.message, blocks: form ? [form, back] : [back] };
  }
}

export function fields({ title, description, priority, due, clock, project, category, tags }: Todo) {
  return { title, description, priority, due, clock, project, category, tags };
}

// O projeto e a tarefa vêm do hospedeiro a cada interação, nunca dos campos do formulário.
function compact(db: Agenda, config: Config, request: PanelRequest, now: Date): Panel {
  const today = day(now);
  const time = now.toTimeString().slice(0, 5);
  const task = reference(request.task_id ?? "");
  const project = reference(request.project_id ?? "");
  const { surface, interaction } = request;
  const chat = surface === "chat";
  const [op, tab, page, target] = interaction?.id.split("_") ?? [];
  const values = interaction?.values ?? {};
  const linked = chat && !!task && (op === "scope" ? values.value : tab) === "linked";
  const filter: Filter = {
    view: chat ? linked ? "all" : "pending" : "today", query: "",
    page: chat && /^\d{1,9}$/.test(page) ? Number(page) : 0,
    scope: chat ? { task, project, linked } : undefined,
  };
  const priority = String(config.priority ?? "normal");
  let text = "";
  if (surface === "message") {
    if (!task || op !== "capture") throw new Invalid("Mensagem inválida.");
    const row = db.save({ title: values.title, description: values.description, priority, project, due: today }, undefined, task);
    return { text: "TODO salvo · " + row.title, blocks: [] };
  }
  if (op === "prev" || op === "next") filter.page = Math.max(0, filter.page + (op === "next" ? 1 : -1));
  const pending = () => db.count({ ...filter, view: "pending", scope: { project, task, linked: false } }, today, false, time);
  const badge = () => chat && config.badge !== false ? pending() : undefined;
  const suffix = (linked ? "linked" : "project") + "_" + filter.page;
  try {
    if (op === "quick") {
      db.save({ title: values.title, priority, project, due: today }, undefined, task);
    } else if (op === "rows" || op === "sent") {
      const row = db.get(Number(op === "sent" ? target : values.item));
      if (row.parent || (chat ? !(task && task === row.task) && (linked || project !== row.project) : row.due !== today))
        throw new Invalid("Item fora desta visão.");
      if (chat && op === "sent" && task && config.delegate === true) {
        db.link(row.id, task);
        text = "Enviado ao agent e vinculado à conversa.";
      } else if (chat && values.action === "compose") {
        return { text: "", badge: badge(), blocks: [
          { type: "compose", id: "sent_" + suffix + "_" + row.id, delegate: !!task && config.delegate === true,
            prompt: [row.title, row.description].filter(Boolean).join("\n\n") },
          button("back_" + suffix, "Voltar à lista"),
        ] };
      } else if (["true", "false"].includes(values.checked)) {
        db.check(row.id, values.checked === "true");
      }
    }
  } catch (error) {
    if (!(error instanceof Invalid)) throw error;
    text = error.message;
  }
  const blocks: PluginBlock[] = [];
  if (chat && task) {
    blocks.push({ type: "tabs", id: "scope", label: "Vínculo", value: linked ? "linked" : "project", options: [
      { id: "project", label: project ? "Projeto" : "Pessoais", count: pending(), tone: "info" },
      { id: "linked", label: "Nesta conversa", tone: "accent",
        count: db.count({ ...filter, view: "all", scope: { project, task, linked: true } }, today, true, time) },
    ] });
  } else if (!chat) {
    const { total, finished } = db.stats(today);
    const late = db.count({ ...filter, view: "late" }, today, false, time);
    blocks.push({ type: "progress", label: total ? finished + " de " + total + " concluídos hoje" : "Sem vencimentos hoje",
      value: finished, max: total || 1 });
    if (late) text = [text, "Atrasados · " + late].filter(Boolean).join("\n");
  }
  blocks.push(inline("quick_" + suffix, "Adicionar para hoje"));
  const { rows, pages, page: current } = db.list(filter, today, chat || config.completed !== false, time);
  if (!rows.length && chat) blocks.push(markdown("Nenhum TODO nesta visão."));
  if (rows.length) blocks.push({
    type: "list", id: "rows_" + suffix, items: rows.slice(0, chat ? rows.length : 5).map((row) => {
      const entry = item(row, today, time);
      return { ...entry, detail: priorities[row.priority] + " · " + entry.detail, project: undefined,
        task: row.task === task || !chat ? undefined : entry.task };
    }), menu: chat ? options({ compose: "Usar no chat" }) : [],
  });
  if (chat && current) blocks.push(button("prev_" + suffix, "Página anterior"));
  if (chat && current + 1 < pages) blocks.push(button("next_" + suffix, "Próxima página"));
  return { text, badge: badge(), blocks };
}
