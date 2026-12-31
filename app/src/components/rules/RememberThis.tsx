// "Lembrar disto", nas ações de uma mensagem do usuário: abre ali mesmo o texto dela, editável, com "Onde" e Guardar.
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { BookmarkIcon } from "lucide-react";
import type { Preference } from "@/api";
import { useSaveAgentPreference, useTask } from "@/lib/daemon";
import { clip, RULE_MAX, saidOf, useConversationProject, wroteFirstRequest } from "@/lib/rules";
import { RuleForm } from "./RuleForm";
import { SavedRule } from "./SavedRule";

/** Vai na linha de ações da mensagem; o que abre ocupa a linha de baixo. */
export function RememberThis({ taskId, text }: { taskId: string; text: string }) {
  const { t } = useTranslation();
  const task = useTask(taskId).data;
  const project = useConversationProject(task);
  const save = useSaveAgentPreference();
  const [open, setOpen] = useState(false);
  const [saved, setSaved] = useState<Preference>();
  const button = useRef<HTMLButtonElement>(null);
  if (task && text === task.prompt && !wroteFirstRequest(task)) return null;
  const close = () => {
    setOpen(false);
    button.current?.focus();
  };
  return (
    <>
      {!saved && (
        <Button
          ref={button}
          aria-expanded={open}
          onClick={() => setOpen(!open)}
          className="text-muted-fg hover:text-fg h-auto gap-1 border-transparent bg-transparent px-1 py-0.5 text-xs font-normal opacity-0 shadow-none group-focus-within:opacity-100 group-hover:opacity-100 aria-expanded:opacity-100 pointer-coarse:opacity-100"
        >
          <BookmarkIcon aria-hidden className="size-3.5" /> {t("rules.remember.button")}
        </Button>
      )}
      {(open || saved) && (
        <div className="order-last flex basis-full justify-end">
          <div className="flex w-[min(28rem,100%)] flex-col items-stretch">
            {saved ? (
              <SavedRule
                id={saved.id}
                text={saved.text}
                initial={saved}
                onRemoved={() => { setSaved(undefined); setOpen(false); }}
              />
            ) : (
              <RuleForm
                initial={clip(text, RULE_MAX)}
                label={t("rules.remember.text")}
                where={{ project }}
                onSave={async (rule, owner) => {
                  setSaved(await save.mutateAsync({ text: rule, owner, said: saidOf(text), task_id: taskId }));
                  setOpen(false);
                }}
                onClose={close}
              />
            )}
          </div>
        </div>
      )}
    </>
  );
}
