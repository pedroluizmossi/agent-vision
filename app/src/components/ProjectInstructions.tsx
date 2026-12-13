import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Textarea } from "@ui-sdk/react/textarea";
import type { Project } from "@/api";
import { useUpdateProject } from "@/lib/daemon";
import { defineControl } from "@/lib/control-actions";

const saveAction = defineControl("projectInstructions.save", "projectInstructions.save");


/** Contexto do projeto que o daemon põe nas instruções de toda tarefa nova dele. */
export function ProjectInstructions({ project }: { project: Project }) {
  const { t } = useTranslation();
  const saved = project.instructions ?? "";
  const [draft, setDraft] = useState(saved);
  const [status, setStatus] = useState<string | null>(null);
  const update = useUpdateProject();
  useEffect(() => setDraft(saved), [saved]);
  const save = async () => {
    setStatus(null);
    try {
      await update.mutateAsync({ id: project.id, instructions: draft });
      setStatus(t("projectInstructions.saved"));
    } catch (e) {
      setStatus(e instanceof Error ? e.message : t("projectInstructions.error"));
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
        <Button {...saveAction.button(() => void save(), { disabled: update.isPending || draft.trim() === saved.trim() })}
          className="bg-primary text-primary-fg border-primary">
          {t("projectInstructions.save")}
        </Button>
        {status && <p role="status" className="text-muted-fg text-sm">{status}</p>}
      </div>
    </section>
  );
}
