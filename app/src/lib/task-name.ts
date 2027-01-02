import i18next from "i18next";
import type { Task } from "@/api";
import { withoutLeadingMarks } from "./image-marks";
import { messageSummary } from "./message";
import { itemNumber } from "./work-item-sources";

type Asked = Pick<Task, "prompt"> & Partial<Pick<Task, "parts">>;
type Named = Asked & Pick<Task, "title"> & Partial<Pick<Task, "source" | "parent_id" | "meta">>;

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

/** O que foi pedido: o texto escrito ou, sem ele, o nome do que foi junto. */
export const taskRequest = (task: Asked): string => messageSummary({ text: task.prompt, parts: task.parts }).trim();

/** Nome de uma tarefa: o que o usuário deu, o do item vinculado ou a primeira linha do pedido, sem a marca da imagem que a abre. */
export function taskName(task: Named): string {
  return ownTitle(task) || itemTitle(task) || (withoutLeadingMarks(taskRequest(task)).split("\n")[0] ?? "");
}

/** O nome onde cabem algumas linhas: sem nome próprio, o pedido inteiro. */
export function taskHeading(task: Named): string {
  return ownTitle(task) || itemTitle(task) || withoutLeadingMarks(taskRequest(task));
}
