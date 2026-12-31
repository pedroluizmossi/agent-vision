import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { cx } from "@/lib/cx";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Textarea } from "@ui-sdk/react/textarea";
import type { Project } from "@/api";
import { useUpdateProject } from "@/lib/daemon";

/** Contexto do projeto que o daemon põe nas instruções de toda tarefa nova dele. */
export function ProjectInstructions({ project }: { project: Project }) {
  const { t } = useTranslation();
  const saved = project.instructions ?? "";
  const [draft, setDraft] = useState(saved);
  const [status, setStatus] = useState<{ ok: boolean; text: string } | null>(null);
  const update = useUpdateProject();
  // Um texto novo no daemon (o que acabou de ser salvo, ou outra janela) só entra se a pessoa não digitou por cima.
  const [base, setBase] = useState(saved);
  if (base !== saved) {
    setBase(saved);
    if (draft.trim() === base.trim()) setDraft(saved);
  }
  const typed = useRef(draft);
  typed.current = draft;
  const save = async () => {
    setStatus(null);
    try {
      await update.mutateAsync({ id: project.id, instructions: draft });
      // Quem continuou digitando ainda tem o que salvar.
      if (typed.current === draft) setStatus({ ok: true, text: t("projectInstructions.saved") });
    } catch (e) {
      setStatus({ ok: false, text: e instanceof Error ? e.message : t("projectInstructions.error") });
    }
  };
  return (
    <section aria-labelledby="pv-instructions" className="flex flex-col gap-2">
      <Field>
        <FieldLabel id="pv-instructions">{t("projectInstructions.title")}</FieldLabel>
        <Textarea
          rows={5}
          value={draft}
          onValueChange={(v) => {
            setDraft(v);
            setStatus(null);
          }}
          placeholder={t("projectInstructions.placeholder")}
          submitShortcut="mod+enter"
          onSubmit={() => void save()}
        />
        <FieldDescription>{t("projectInstructions.hint")}</FieldDescription>
      </Field>
      <div className="flex items-center gap-3">
        <Button onClick={() => void save()} disabled={update.isPending || draft.trim() === saved.trim()}
          className="bg-primary text-primary-fg border-primary">
          {t("projectInstructions.save")}
        </Button>
        {status && (
          <p role={status.ok ? "status" : "alert"} className={cx("text-sm", status.ok ? "text-muted-fg" : "text-failed")}>{status.text}</p>
        )}
      </div>
    </section>
  );
}
