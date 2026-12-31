// O texto de uma regra à vista para escrever ou corrigir: o "Lembrar disto" (com "Onde"), o "Editar" e a tela Memória. Enter guarda, Esc fecha.
import { useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Textarea } from "@ui-sdk/react/textarea";
import type { Project, RuleOwner } from "@/api";
import { EVERYWHERE, RULE_MAX } from "@/lib/rules";
import { OwnerSelect } from "./OwnerSelect";

export function RuleForm({ initial, label, placeholder, where, onSave, onClose }: {
  initial: string;
  label: string;
  placeholder?: string;
  /** Presente: mostra o "Onde", começando no projeto da conversa quando há um. */
  where?: { project: Project | undefined };
  onSave: (text: string, owner: RuleOwner) => Promise<unknown>;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const [text, setText] = useState(initial);
  const [chosen, setChosen] = useState<RuleOwner | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const owner = chosen ?? (where?.project ? { kind: "project" as const, id: where.project.id } : EVERYWHERE);
  const submit = async (e?: FormEvent) => {
    e?.preventDefault();
    if (!text.trim() || saving) return;
    setSaving(true);
    setError(null);
    try {
      await onSave(text.trim(), owner);
    } catch (err) {
      setError((err as Error).message);
    }
    setSaving(false);
  };
  return (
    <form onSubmit={submit} className="border-line flex w-full flex-col gap-2 rounded-md border p-2 text-start">
      <Textarea
        value={text}
        onChange={(e) => setText(e.currentTarget.value)}
        aria-label={label}
        placeholder={placeholder}
        maxLength={RULE_MAX}
        rows={2}
        autoFocus
        className="w-full resize-y text-sm"
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            onClose();
          } else if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
            e.preventDefault();
            void submit();
          }
        }}
      />
      {where && <OwnerSelect project={where.project} value={owner} onChange={setChosen} disabled={saving} />}
      <div className="flex gap-2">
        <Button type="submit" data-variant="solid" disabled={!text.trim() || saving} className="h-7 text-xs">{t("rules.save")}</Button>
        <Button type="button" data-variant="ghost" onClick={onClose} className="text-muted-fg h-7 text-xs">{t("rules.cancel")}</Button>
      </div>
      {error && <p role="alert" className="text-failed text-xs">{error}</p>}
    </form>
  );
}
