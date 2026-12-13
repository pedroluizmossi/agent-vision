import { targetAction } from "@/lib/context-menus/registry";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import { PinIcon, PinOffIcon } from "lucide-react";
import type { Task } from "@/api";
import { useAnnotateTask } from "@/lib/daemon";

/** Fixar a tarefa no topo da lateral. */
export function PinButton({ task }: { task: Task }) {
  const { t } = useTranslation();
  const annotate = useAnnotateTask();
  const pinned = !!task.pinned;
  const action = targetAction({
    kind: "task", task, pinning: annotate.isPending,
    pin: () => annotate.mutate({ id: task.id, pinned: !pinned }, {
      onError: (e) => toast.error(t("task.annotateError"), { description: e.message }),
    }),
  }, pinned ? "unpin" : "pin");
  return (
    <Button
      aria-pressed={pinned}
      aria-label={t(pinned ? "task.unpin" : "task.pin")}
      title={t(pinned ? "task.unpin" : "task.pin")}
      {...action.button}
      className={pinned ? "text-primary" : "text-muted-fg"}
    >
      {pinned ? <PinOffIcon aria-hidden /> : <PinIcon aria-hidden />}
    </Button>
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
    <Collapsible defaultOpen={saved.length > 0}>
      <CollapsibleTrigger className="h-auto border-0 bg-transparent px-0 text-sm font-medium">
        {t("task.notes")}
      </CollapsibleTrigger>
      <CollapsiblePanel className="mt-2 flex flex-col gap-1">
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
      </CollapsiblePanel>
    </Collapsible>
  );
}
