// A linha da `rule_suggest` no lugar da chamada: sugerida (Guardar e Não), já guardada ou fora das listas. Quem acha a regra é o id
// do resultado.
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import type { Preference } from "@/api";
import { useAcceptRule, useAgentPreferences, useDismissRule, useRuleSuggestions } from "@/lib/daemon";
import { useOwnerName } from "@/lib/rules";
import { NoteAction, RuleNote } from "./RuleNote";
import { SavedRule } from "./SavedRule";

export function SuggestionLine({ id, text, said }: { id: string; text: string; said?: string }) {
  const { t } = useTranslation();
  const suggestions = useRuleSuggestions();
  const rules = useAgentPreferences();
  const accept = useAcceptRule();
  const dismiss = useDismissRule();
  const ownerName = useOwnerName();
  // Aceita aqui, a regra é a que o daemon devolveu.
  const [accepted, setAccepted] = useState<Preference>();
  const ruleId = accepted?.id ?? id;
  const suggestion = accepted ? undefined : suggestions.data?.find((s) => s.id === id);
  const saved = accepted ?? rules.data?.find((r) => r.id === ruleId);

  if (saved) return <SavedRule id={ruleId} text={saved.text} initial={accepted} />;
  if (!suggestion) {
    const loading = suggestions.data === undefined || rules.data === undefined || suggestions.isFetching || rules.isFetching;
    // Carregando, ainda não dá para dizer que ela saiu das listas.
    return (
      <RuleNote tone="gone" label={t("rules.suggest.title")}>
        <p className={loading ? "text-fg" : undefined}>{text}</p>
      </RuleNote>
    );
  }
  const fail = (e: Error) => void toast.error(t("rules.suggest.error"), { description: e.message });
  const busy = accept.isPending || dismiss.isPending;
  return (
    <RuleNote
      tone="suggested"
      label={t("rules.suggest.title")}
      actions={
        <>
          <NoteAction disabled={busy} onClick={() => void accept.mutateAsync({ id }).then(setAccepted).catch(fail)}>
            {t(`rules.suggest.keep.${suggestion.owner.kind}`, { name: ownerName(suggestion.owner) })}
          </NoteAction>
          <NoteAction disabled={busy} onClick={() => void dismiss.mutateAsync(id).catch(fail)}>{t("rules.suggest.no")}</NoteAction>
        </>
      }
    >
      <p>{suggestion.text}</p>
      {(suggestion.said ?? said) && <p className="text-muted-fg text-xs">{t("rules.suggest.said", { said: suggestion.said ?? said })}</p>}
    </RuleNote>
  );
}
