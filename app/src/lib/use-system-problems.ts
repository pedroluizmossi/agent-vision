// O que não está bem no agent-vision agora, montado das consultas do daemon. A aba Sistema e o painel do assistente mostram a
// mesma lista; as regras ficam em `lib/system-diagnostics.ts`.
import { useAgentVersions, useAgents, useHealth, useSystem, useSystemTools } from "@/lib/daemon";
import { usePlugins, usePluginUsage } from "@/lib/plugins";
import { connectionState, systemProblems } from "@/lib/system-diagnostics";

export function useSystemProblems(active: boolean) {
  const system = useSystem(active);
  const health = useHealth(active);
  const agentsQuery = useAgents();
  const agents = agentsQuery.data ?? [];
  const tools = useSystemTools(active);
  const plugins = usePlugins(active).data;
  const installed = agents.filter((agent) => agent.available).map((agent) => agent.kind);
  const { versions, errors: versionErrors } = useAgentVersions(installed, active);
  const pluginUsage = usePluginUsage().data;
  const connection = connectionState(
    { data: system.data, error: system.error ?? undefined, updatedAt: system.dataUpdatedAt },
    { data: health.data, error: health.error ?? undefined, updatedAt: health.dataUpdatedAt },
  );
  const input = { system: system.data, health: health.data, agents, versionErrors, tools: tools.data, plugins, pluginUsage };
  return {
    input, versions, connection, problems: systemProblems(input),
    /** Ainda falta uma resposta: dizer "tudo certo" agora seria cedo. */
    checking: system.isPending || health.isPending || agentsQuery.isPending || tools.isPending,
  };
}
