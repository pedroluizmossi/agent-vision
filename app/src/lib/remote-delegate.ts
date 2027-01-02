// As escolhas de Nova tarefa quando ela vai para outra máquina: tudo sai do catálogo dela, e o que ela deixou de ter não vai no pedido.
import type { AgentKind, Autonomy, Catalog, RemoteSpec } from "@/api";

/** `null`: vale o padrão da máquina. */
export interface RemoteFields {
  projectId: string | null;
  agent: AgentKind | null;
  presetId: string | null;
  account: string | null;
  model: string | null;
  effort: string | null;
  autonomy: Autonomy;
  isolated: boolean;
}

/**
 * As escolhas que ainda valem no catálogo de agora, com o que cada uma oferece. Sem projeto escolhido, só o único que houver: o primeiro
 * da lista muda com o catálogo, e a tarefa não pode ir para um projeto que ninguém escolheu.
 */
export function resolveRemoteFields(fields: RemoteFields, catalog: Catalog) {
  const project = fields.projectId ? catalog.projects.find((p) => p.id === fields.projectId) : catalog.projects.length === 1 ? catalog.projects[0] : undefined;
  const preset = catalog.presets.find((p) => p.id === fields.presetId);
  const agent = catalog.agents.find((a) => a.kind === (preset?.agent ?? fields.agent));
  const account = agent?.accounts.find((a) => a.id === fields.account);
  const model = agent?.models.find((m) => m.id === fields.model);
  const effort = model?.efforts.find((e) => e === fields.effort);
  return {
    project, preset, agent, account, model, effort,
    autonomy: project?.full ? fields.autonomy : ("read_only" as const),
    isolated: !!project?.git && fields.isolated,
  };
}

/** O pedido: só o que foi escolhido vai, e o resto fica com os padrões da máquina. */
export function remoteSpec(fields: RemoteFields, catalog: Catalog, prompt: string): RemoteSpec | null {
  const { project, preset, agent, account, model, effort, autonomy, isolated } = resolveRemoteFields(fields, catalog);
  if (!project || !prompt.trim()) return null;
  return {
    project_id: project.id, prompt, autonomy, isolated,
    ...(preset ? { preset_id: preset.id } : agent && { agent: agent.kind }),
    ...(account && { account: account.id }),
    ...(model && { model: model.id }),
    ...(effort && { effort }),
  };
}
