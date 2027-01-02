import { useTranslation } from "react-i18next";
import { useState } from "react";
import { Input } from "@ui-sdk/react/input";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import type { AgentHelpers } from "@/api";
import { SettingLine, SettingsGroup } from "@/components/settings/SettingsGroup";
import { useAgentHelpers, useSaveAgentHelpers } from "@/lib/daemon/agent-helpers";

const HELPERS = ["turn_notes", "suggest_tasks", "wrap_up", "resume_on_limit", "shorten_references"] as const satisfies readonly (keyof AgentHelpers)[];
/** Os limites do daemon para `shorten_references_at`. */
const MIN_AT = 50;
const MAX_AT = 95;

/** O que o agent-vision faz pelo agent durante a conversa. As opções ficam no daemon e valem ao mudar a chave. */
export function AgentHelpersPanel() {
  const { t } = useTranslation();
  const helpers = useAgentHelpers();
  const save = useSaveAgentHelpers();
  const error = save.error ?? helpers.error;
  return (
    <SettingsGroup title={t("agentHelpers.title")} description={t("agentHelpers.description")}>
      {HELPERS.map((helper) => (
        <SettingLine key={helper} inline label={t(`agentHelpers.${helper}`)} hint={t(`agentHelpers.${helper}.hint`)}>
          <Switch aria-label={t(`agentHelpers.${helper}`)} checked={helpers.data?.[helper] ?? false} disabled={!helpers.data || save.isPending}
            onCheckedChange={(on) => save.mutate({ [helper]: on })}>
            <SwitchThumb />
          </Switch>
        </SettingLine>
      ))}
      {helpers.data?.shorten_references && <ShortenAt key={helpers.data.shorten_references_at} value={helpers.data.shorten_references_at} disabled={save.isPending} onChange={(at) => save.mutate({ shorten_references_at: at })} />}
      {error && <p role="alert" className="text-failed text-xs">{error.message}</p>}
    </SettingsGroup>
  );
}

/** A partir de quantos por cento da janela as referências vão encurtadas. Grava ao sair do campo; fora dos limites, volta. */
function ShortenAt({ value, disabled, onChange }: { value: number; disabled: boolean; onChange: (value: number) => void }) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState(String(value));
  const commit = () => {
    const next = Number(draft);
    if (!Number.isInteger(next) || next < MIN_AT || next > MAX_AT) setDraft(String(value));
    else if (next !== value) onChange(next);
  };
  return (
    <SettingLine inline label={t("agentHelpers.shorten_references_at")} hint={t("agentHelpers.shorten_references_at.hint", { min: MIN_AT, max: MAX_AT })}>
      <Input type="number" inputMode="numeric" step={1} min={MIN_AT} max={MAX_AT} className="w-20 tabular-nums" aria-label={t("agentHelpers.shorten_references_at")}
        disabled={disabled} value={draft} onChange={(e) => setDraft(e.currentTarget.value)} onBlur={commit}
        onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); }} />
    </SettingLine>
  );
}
