// As regras com dono na conversa: o nome do dono, o projeto de quem conversa, o "Valer sempre" e a leitura do que a `rule_suggest`
// devolveu. Só entra o que o usuário mandou guardar: nada aqui guarda sem um clique.
import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import type { Project, RuleOwner, Task } from "@/api";
import { useBots, useProjects, useRemoveAgentPreference, useSaveAgentPreference } from "@/lib/daemon";
import { daemonTool } from "@/lib/mcp-apps";
import { projectOf } from "@/lib/projects";

/** Até onde vão o texto de uma regra e o `said` dela no daemon. */
export const RULE_MAX = 300;
const SAID_MAX = 200;

export const EVERYWHERE: RuleOwner = { kind: "everywhere" };

/** Corta por caracteres, como o daemon conta. */
export function clip(text: string, max: number): string {
  const chars = [...text.trim()];
  return chars.length > max ? chars.slice(0, max).join("").trim() : text.trim();
}

/** O começo da mensagem ou a opção marcada: o que acompanha a regra para dizer de onde ela veio. */
export const saidOf = (text: string): string => clip(text.replace(/\s+/g, " "), SAID_MAX);

/** A opção clicada numa pergunta não é frase do usuário: quem a escreveu foi o agent. Uma linha que começa pela letra dela. */
export const isChosenOption = (text: string): boolean => /(^|"\): )[A-H]\) [^\n]*$/.test(text.trim());

/** O primeiro pedido é do usuário: não veio de quem delegou, de um bot, de um agendamento, de um workflow ou de uma tarefa sugerida. */
export const wroteFirstRequest = ({ parent_id, meta }: Pick<Task, "parent_id" | "meta">): boolean =>
  !parent_id && !["bot.id", "schedule.id", "workflow-run.id", "suggested.task"].some((key) => meta?.[key]);

/** Junta as regras do mesmo dono. */
export const ownerKey = (owner: RuleOwner): string => ("id" in owner ? `${owner.kind}:${owner.id}` : owner.kind);

type Folder = Pick<Task, "cwd" | "origin_dir" | "worktree">;

/** O projeto da conversa: o dono de "só no <projeto>". */
export function useConversationProject(task: Folder | null | undefined): Project | undefined {
  const projects = useProjects().data ?? [];
  return task ? projectOf(task.origin_dir ?? task.worktree?.repo ?? task.cwd, projects) : undefined;
}

/** O nome do projeto ou do bot dono da regra. */
export function useOwnerName() {
  const { t } = useTranslation();
  const projects = useProjects().data ?? [];
  const bots = useBots().data ?? [];
  return (owner: RuleOwner): string | undefined => {
    if (owner.kind === "project") return projects.find((p) => p.id === owner.id)?.name ?? t("rules.owner.project");
    if (owner.kind === "bot") return bots.find((b) => b.id === owner.id)?.name ?? t("rules.owner.bot");
    return undefined;
  };
}

export interface NewRule {
  text: string;
  owner: RuleOwner;
  said: string;
  taskId: string;
}

/** "Valer sempre": guarda antes de a resposta seguir. A falha é avisada e não segura a resposta. Devolve se guardou. */
export function useKeepRule() {
  const { t } = useTranslation();
  const save = useSaveAgentPreference();
  const remove = useRemoveAgentPreference();
  const projects = useProjects().data ?? [];
  return async ({ text, owner, said, taskId }: NewRule): Promise<boolean> => {
    try {
      const saved = await save.mutateAsync({ text, owner, said: saidOf(said), task_id: taskId });
      const where = owner.kind === "project" ? "project" : "everywhere";
      const name = owner.kind === "project" ? projects.find((p) => p.id === owner.id)?.name ?? t("rules.owner.project") : undefined;
      toast.success(t(`rules.keep.saved.${where}`, { name }), {
        description: t(`rules.keep.hint.${where}`),
        duration: 10_000,
        action: {
          label: t("rules.undo"),
          onAction: () => void remove.mutateAsync(saved.id).catch((e: Error) => void toast.error(t("rules.removeError"), { description: e.message })),
        },
      });
      return true;
    } catch (e) {
      toast.error(t("rules.keep.error"), { description: (e as Error).message });
      return false;
    }
  };
}

const record = (value: unknown): Record<string, unknown> | undefined =>
  value && typeof value === "object" && !Array.isArray(value) ? value as Record<string, unknown> : undefined;

function json(value: unknown): unknown {
  if (typeof value !== "string") return value;
  try {
    return JSON.parse(value);
  } catch {
    return undefined;
  }
}

export const isRuleSuggest = (name: string, input?: unknown): boolean => daemonTool(name, input) === "rule_suggest";

/** O que a `rule_suggest` sugeriu: o id no resultado e, para quando a regra já não existe, o texto na chamada. */
export function ruleSuggestionOf(name: string, input: unknown, output: unknown): { id: string; text: string; said?: string } | null {
  const id = record(json(output))?.id;
  // No Oh My Pi a chamada vem por `av_call`, com os argumentos dentro.
  const args = record(name === "av_call" ? json(record(input)?.arguments ?? record(input)?.args) : input);
  const text = args?.text;
  if (typeof id !== "string" || typeof text !== "string") return null;
  return { id, text, ...(typeof args?.said === "string" && args.said.trim() ? { said: args.said } : {}) };
}
