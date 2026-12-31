// Uma regra guardada: "Guardado em X", com Editar e Desfazer. Fora das listas (desfeita ou apagada em outro lugar), o texto
// fica apagado e sem botões.
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import type { Preference } from "@/api";
import { useAgentPreferences, useRemoveAgentPreference, useSaveAgentPreference } from "@/lib/daemon";
import { useOwnerName } from "@/lib/rules";
import { NoteAction, RuleNote } from "./RuleNote";
import { RuleForm } from "./RuleForm";

export function SavedRule({ id, text, initial, onRemoved }: {
  id: string;
  /** O que mostrar apagado quando a regra não está mais nas listas. */
  text: string;
  /** A regra que acabou de ser guardada, para não piscar enquanto a lista é relida. */
  initial?: Preference;
  onRemoved?: () => void;
}) {
  const { t } = useTranslation();
  const rules = useAgentPreferences();
  const save = useSaveAgentPreference();
  const remove = useRemoveAgentPreference();
  const ownerName = useOwnerName();
  const [editing, setEditing] = useState(false);
  const loading = rules.data === undefined || rules.isFetching;
  const rule = rules.data?.find((r) => r.id === id) ?? (loading ? initial : undefined);

  if (!rule) {
    return (
      <RuleNote tone="gone" label={t("rules.saved.gone")}>
        <p>{text}</p>
        {!loading && <p className="text-xs">{t("rules.saved.gone")}</p>}
      </RuleNote>
    );
  }
  if (editing) {
    return (
      <RuleForm
        initial={rule.text}
        label={t("rules.remember.text")}
        onSave={async (next) => {
          await save.mutateAsync({ id, text: next });
          setEditing(false);
        }}
        onClose={() => setEditing(false)}
      />
    );
  }
  const saved = t(`rules.saved.${rule.owner.kind}`, { name: ownerName(rule.owner) });
  return (
    <RuleNote
      tone="saved"
      label={saved}
      actions={
        <>
          <NoteAction onClick={() => setEditing(true)}>{t("rules.edit")}</NoteAction>
          <NoteAction
            disabled={remove.isPending}
            onClick={() => void remove.mutateAsync(id).then(() => onRemoved?.())
              .catch((e: Error) => void toast.error(t("rules.removeError"), { description: e.message }))}
          >
            {t("rules.undo")}
          </NoteAction>
        </>
      }
    >
      <p>{rule.text}</p>
      <p className="text-muted-fg text-xs">{saved}</p>
    </RuleNote>
  );
}
