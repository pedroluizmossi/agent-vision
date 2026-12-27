import { ActionButton } from "./ActionButton";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { DetailGroup } from "./DetailGroup";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import { NotebookPenIcon, PinIcon, PinOffIcon } from "lucide-react";
import type { Task } from "@/api";
import { useAnnotateTask } from "@/lib/daemon";

/** Fixar a tarefa no topo da lateral. */
export function PinButton({ task }: { task: Task }) {
  const { t } = useTranslation();
  const pinned = !!task.pinned;
  return (
    <ActionButton id={pinned ? "task.unpin" : "task.pin"} target={{ kind: "task", task }} pressed={pinned}
      aria-label={t(pinned ? "task.unpin" : "task.pin")} hint={t(pinned ? "task.unpin" : "task.pin")}
      className={`size-8 border-transparent bg-transparent p-0 shadow-none ${pinned ? "text-primary" : "text-muted-fg hover:text-fg"}`}>
      {pinned ? <PinOffIcon aria-hidden /> : <PinIcon aria-hidden />}
    </ActionButton>
  );
}

/** Anotações do usuário sobre a tarefa, salvas no daemon ao sair do campo ou com Ctrl+Enter. */
export function TaskNotes({ task }: { task: Task }) {
  const { t } = useTranslation();
  const annotate = useAnnotateTask();
  const saved = task.notes ?? "";
  const [draft, setDraft] = useState(saved);
  const [state, setState] = useState<"idle" | "saving" | "saved">("idle");
  // Outra janela mudou as notas: acompanha, a menos que haja edição pendente aqui.
  const [base, setBase] = useState(saved);
  useEffect(() => {
    setDraft((current) => (current.trimEnd() === base.trimEnd() ? saved : current));
    setBase(saved);
  }, [saved]);

  const save = async () => {
    if (draft.trimEnd() === saved) return;
    setState("saving");
    try {
      await annotate.mutateAsync({ id: task.id, notes: draft });
      setState("saved");
    } catch (e) {
      setState("idle");
      toast.error(t("task.annotateError"), { description: e instanceof Error ? e.message : undefined });
    }
  };

  return (
    <DetailGroup id="notes" icon={NotebookPenIcon} label={t("task.notes")} initial={saved.length > 0}>
        <Textarea
          rows={3}
          aria-label={t("task.notes")}
          placeholder={t("task.notesPlaceholder")}
          value={draft}
          onValueChange={(value) => {
            setDraft(value);
            setState("idle");
          }}
          onBlur={() => void save()}
          submitShortcut="mod+enter"
          onSubmit={() => void save()}
        />
        <p role="status" className="text-muted-fg text-xs">
          {state === "saving" ? t("task.notesSaving") : state === "saved" ? t("task.notesSaved") : t("task.notesHint")}
        </p>
    </DetailGroup>
  );
}
