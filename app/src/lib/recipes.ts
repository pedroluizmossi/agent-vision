// As receitas do Orquestrar: workflows prontos que o daemon segue passo a passo, no lugar da conversa que coordena. Cada uma é um
// modelo (`crates/core/src/workflows/templates`) que vira um arquivo da pessoa, com o id do modelo no nome, no primeiro uso. Daí em
// diante vale o arquivo: o que ela mudar nele muda o Orquestrar, e apagá-lo traz o modelo de volta.
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { api, type WorkflowInfo } from "@/api";
import type { MessagePart } from "@/bindings/core";
import i18n from "@/lib/i18n";
import { workflowKeys } from "@/lib/daemon/workflows";
import { WORKFLOW_RUNS_KEY } from "@/lib/workflows";

export const RECIPES = ["orchestrate-fast", "orchestrate-standard", "orchestrate-strict"] as const;
export type Recipe = (typeof RECIPES)[number];

export const isRecipe = (mode: string): mode is Recipe => (RECIPES as readonly string[]).includes(mode);

/** O arquivo da receita, criado a partir do modelo se ainda não existe. */
export async function recipeFile(recipe: Recipe): Promise<WorkflowInfo> {
  const find = async () => (await api.workflows()).find((w) => w.name === recipe);
  const existing = await find();
  if (existing) return existing;
  const templates = await api.workflowTemplates(i18n.language.startsWith("pt") ? "pt" : "en");
  const source = templates.find((template) => template.id === recipe)?.source;
  if (!source) throw new Error(i18n.t("orch.recipe.missing"));
  await api.createWorkflow(recipe, source);
  const created = await find();
  if (!created) throw new Error(i18n.t("orch.recipe.missing"));
  return created;
}

/** A entrada que recebe o pedido: a primeira obrigatória. `null`: a pessoa mudou a receita e ela pede mais do que o pedido. */
export function requestInput(info: Pick<WorkflowInfo, "inputs">): string | null {
  const required = info.inputs.filter((input) => input.required);
  return required.length === 1 && ["text", "string"].includes(required[0]!.type) ? required[0]!.id : null;
}

/** Começa uma receita num projeto com o pedido escrito. Devolve a execução. */
export function useStartRecipe() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async ({ recipe, project, request, parts, attachments }: { recipe: Recipe; project: string; request: string; parts?: MessagePart[]; attachments?: string[] }) => {
      const info = await recipeFile(recipe);
      const input = requestInput(info);
      if (!input) throw new Error(i18n.t("orch.recipe.inputs"));
      return api.runWorkflow(info.name, project, { [input]: request }, attachments, parts);
    },
    onSettled: () => {
      void qc.invalidateQueries({ queryKey: workflowKeys.list });
      void qc.invalidateQueries({ queryKey: WORKFLOW_RUNS_KEY });
    },
  });
}
