import { useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { PencilIcon, PlusIcon, TrashIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { toast } from "@ui-sdk/react/toast";
import type { Preference } from "@/api";
import { SettingsGroup } from "@/components/settings/SettingsGroup";
import { useAgentPreferences, useRemoveAgentPreference, useSaveAgentPreference } from "@/lib/daemon";
import { count, dateMedium } from "@/lib/format";

/** O daemon recusa textos maiores e listas mais longas (`av_core::preferences`). */
const MAX_CHARS = 300;
const MAX_ITEMS = 20;

/** O que todo agent deve saber do jeito de trabalhar do usuário: vai nas instruções de toda tarefa nova (ADR 0108). */
export function AgentPreferencesPanel() {
  const { t } = useTranslation();
  const saved = useAgentPreferences();
  const list = saved.data ?? [];
  return (
    <SettingsGroup title={t("agentPreferences.title")} description={t("agentPreferences.description")}>
      <div className="flex flex-col gap-1.5 px-3 py-3">
        <PreferenceForm full={list.length >= MAX_ITEMS} />
        <p className="text-muted-fg text-xs tabular-nums">
          {saved.isSuccess && list.length === 0 ? t("agentPreferences.empty") : t("agentPreferences.count", { used: count(list.length), max: count(MAX_ITEMS) })}
        </p>
        {saved.isError && <p role="alert" className="text-failed text-sm">{saved.error.message || t("agentPreferences.loadError")}</p>}
      </div>
      {list.length > 0 && (
        <ul aria-label={t("agentPreferences.list")} className="divide-line divide-y">
          {list.map((item) => <PreferenceRow key={item.id} item={item} />)}
        </ul>
      )}
    </SettingsGroup>
  );
}

/** Escreve uma preferência nova ou muda a `item`. O texto só sai do campo depois que o daemon aceita. */
function PreferenceForm({ item, full, onClose }: { item?: Preference; full?: boolean; onClose?: () => void }) {
  const { t } = useTranslation();
  const save = useSaveAgentPreference();
  const [text, setText] = useState(item?.text ?? "");
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!text.trim() || save.isPending) return;
    save.mutate({ id: item?.id, text }, { onSuccess: () => (item ? onClose?.() : setText("")) });
  };
  return (
    <form onSubmit={submit} className="flex min-w-0 flex-col gap-1.5">
      <div className="flex min-w-0 flex-wrap gap-2">
        <Input
          autoFocus={!!item}
          className="min-w-48 flex-1"
          aria-label={t(item ? "agentPreferences.text" : "agentPreferences.new")}
          placeholder={item ? undefined : t("agentPreferences.placeholder")}
          maxLength={MAX_CHARS}
          disabled={full}
          value={text}
          onChange={(e) => {
            if (save.isError) save.reset();
            setText(e.currentTarget.value);
          }}
          onKeyDown={(e) => {
            if (e.key !== "Escape" || !onClose) return;
            // O Esc fecha a edição, e não as Configurações.
            e.preventDefault();
            e.stopPropagation();
            onClose();
          }}
        />
        <Button type="submit" disabled={!text.trim() || full || save.isPending} className="bg-primary text-primary-fg border-primary">
          {!item && <PlusIcon aria-hidden />} {t(item ? "agentPreferences.save" : "agentPreferences.add")}
        </Button>
        {onClose && <Button type="button" onClick={onClose}>{t("agentPreferences.cancel")}</Button>}
      </div>
      {save.isError && <p role="alert" className="text-failed text-sm">{save.error.message}</p>}
    </form>
  );
}

function PreferenceRow({ item }: { item: Preference }) {
  const { t } = useTranslation();
  const [editing, setEditing] = useState(false);
  const remove = useRemoveAgentPreference();
  const restore = useSaveAgentPreference();
  const erase = () =>
    remove.mutate(item.id, {
      onSuccess: () => void toast.success(t("agentPreferences.removed"), {
        description: item.text,
        // A linha já saiu da tela quando se clica: só a promessa traz a recusa.
        action: {
          label: t("agentPreferences.undo"),
          onAction: () => void restore.mutateAsync({ text: item.text })
            .catch((e: Error) => void toast.error(t("agentPreferences.restoreError"), { description: e.message })),
        },
      }),
      onError: (e) => void toast.error(t("agentPreferences.removeError"), { description: e.message }),
    });
  if (editing) return <li className="px-3 py-2.5"><PreferenceForm item={item} onClose={() => setEditing(false)} /></li>;
  return (
    <li className="flex items-start justify-between gap-3 px-3 py-2.5">
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="text-sm wrap-anywhere">{item.text}</span>
        {item.source === "assistant" && <span className="text-muted-fg text-xs">{t("agentPreferences.fromAssistant", { date: dateMedium(item.created_at) })}</span>}
      </div>
      <div className="flex shrink-0 gap-1">
        <Button type="button" onClick={() => setEditing(true)} className="text-muted-fg h-auto border-transparent bg-transparent p-1.5 shadow-none"
          aria-label={t("agentPreferences.edit", { text: item.text })} title={t("agentPreferences.editShort")}>
          <PencilIcon aria-hidden className="size-3.5" />
        </Button>
        <Button type="button" onClick={erase} disabled={remove.isPending} className="text-muted-fg h-auto border-transparent bg-transparent p-1.5 shadow-none"
          aria-label={t("agentPreferences.remove", { text: item.text })} title={t("agentPreferences.removeShort")}>
          <TrashIcon aria-hidden className="size-3.5" />
        </Button>
      </div>
    </li>
  );
}
