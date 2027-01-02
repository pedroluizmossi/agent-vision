import i18next from "i18next";
import type { Task } from "@/api";
import { splitContext } from "./context-data";
import { splitScreen } from "./screen-line";
import { itemNumber } from "./work-item-sources";

type Named = Pick<Task, "prompt" | "title"> & Partial<Pick<Task, "source" | "parent_id" | "meta">>;

// A preferência vale para nomes montados fora dos componentes; quem a lê das configurações é o shell do app.
let itemTitles = true;
export function setItemTitles(on: boolean) {
  itemTitles = on;
}

/** `#12 · título` da tarefa vinculada a um item. Subtarefas herdam a origem e ficariam todas iguais. */
export function itemTitle(task: Partial<Pick<Task, "source" | "parent_id">>): string | null {
  if (!itemTitles || !task.source || task.parent_id) return null;
  return `${itemNumber(task.source.provider, task.source.id)} · ${task.source.title}`;
}

/** A revisão de um passo de workflow: o daemon a nomeia em português, e a tela diz no idioma dela. */
const REVIEW_META = "workflow-run.review";
const ownTitle = (task: Named) => {
  const title = task.title?.trim();
  return title && task.meta?.[REVIEW_META] ? title.replace(": revisão de ", `: ${i18next.t("workflows.review.titleOf")} `) : title;
};

/** Nome de uma tarefa: o que o usuário deu, o do item vinculado ou a primeira linha do pedido. */
export function taskName(task: Named): string {
  return ownTitle(task) || itemTitle(task) || (task.prompt.trim().split("\n")[0] ?? "");
}

/** O nome onde cabem algumas linhas: sem nome próprio, o pedido inteiro. */
export function taskHeading(task: Named): string {
  return ownTitle(task) || itemTitle(task) || splitContext(splitScreen(task.prompt).text).text;
}
