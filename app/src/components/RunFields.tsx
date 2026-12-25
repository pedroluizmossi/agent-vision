// CLI, conta, modelo e esforço nos formulários curtos (o assistente de planejamento, o "Configurar com IA", o envio aos
// dependentes). O que o usuário não mexeu fica `undefined` e não vai no envio: quem decide é o daemon (ADR 0065).
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Select, SelectContent, SelectItem, SelectLabel, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { type AgentKind } from "@/api";
import { useAgents } from "@/lib/daemon";
import { useRunAccount, useRunChoice } from "@/lib/run-choice";
import { AccountField } from "./AccountPicker";
import { ModelFields } from "./ModelFields";

/** `null` em modelo e esforço é o padrão da CLI, escolhido ali. */
interface Picked {
  agent: AgentKind;
  model?: string | null;
  effort?: string | null;
  account?: string;
}

export function useRunFields(cwd: string | undefined, enabled = true) {
  const agents = (useAgents().data ?? []).filter((agent) => agent.available);
  const [picked, setPicked] = useState<Picked>();
  const choice = useRunChoice({ cwd, agent: picked?.agent }, enabled);
  const wanted = picked?.agent ?? choice?.agent;
  const agent = agents.find(({ kind }) => kind === wanted)?.kind ?? agents[0]?.kind;
  const own = picked?.agent === agent ? picked : undefined;
  // A CLI do padrão pode não estar instalada: a resposta é de outra, e nada dela vale aqui.
  const settled = choice?.agent === agent ? choice : undefined;
  const run = useRunAccount(agent, own?.account ?? null, choice);
  return {
    agents,
    agent,
    model: own?.model !== undefined ? own.model : (settled?.model ?? null),
    effort: own?.effort !== undefined ? own.effort : own?.model !== undefined ? null : (settled?.effort ?? null),
    run,
    pickAgent: (next: AgentKind) => next !== agent && setPicked({ agent: next }),
    pick: (patch: Omit<Partial<Picked>, "agent">) => agent && setPicked((current) => ({ ...(current?.agent === agent ? current : {}), agent, ...patch })),
    /** O que vai no envio, além da CLI: texto vazio pede o padrão dela. */
    request: {
      ...(own?.model !== undefined ? { model: own.model ?? "" } : {}),
      ...(own?.effort !== undefined ? { effort: own.effort ?? "" } : {}),
      ...(own?.account ? { account: own.account } : {}),
    },
  };
}

export function RunFields({ fields, label, enabled = true, agentOnly = false }: {
  fields: ReturnType<typeof useRunFields>;
  /** Rótulo do seletor da CLI. */
  label: string;
  /** Consultar o catálogo abre a CLI: só com o formulário à vista. */
  enabled?: boolean;
  /** Só a CLI: a conta e o modelo ficam com os padrões. */
  agentOnly?: boolean;
}) {
  const { t } = useTranslation();
  const { agents, agent, model, effort, run } = fields;
  if (!agent) return null;
  return (
    <>
      <div className="flex min-w-0 flex-col gap-[calc(var(--ui-spacing)*1.5)]">
        <Select value={agent} items={agents.map((a) => ({ value: a.kind, label: a.label }))}
          onValueChange={(value) => { if (value) fields.pickAgent(value as AgentKind); }}>
          <SelectLabel>{label || t("delegate.agent")}</SelectLabel>
          <SelectTrigger className="w-full"><SelectValue /></SelectTrigger>
          <SelectContent>{agents.map((a) => <SelectItem key={a.kind} value={a.kind}>{a.label}</SelectItem>)}</SelectContent>
        </Select>
      </div>
      {!agentOnly && <AccountField run={run} onChange={(account) => fields.pick({ account })} />}
      {!agentOnly && (
        <ModelFields agent={agent} account={run.account} enabled={enabled} model={model} effort={effort}
          onModelChange={(value) => fields.pick({ model: value })}
          onEffortChange={(value) => fields.pick({ effort: value })} />
      )}
    </>
  );
}
