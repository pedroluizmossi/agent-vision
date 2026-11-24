import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
} from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldError, FieldLabel } from "@ui-sdk/react/field";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Textarea } from "@ui-sdk/react/textarea";
import { PlayIcon, SendIcon } from "lucide-react";
import type { AgentKind, Autonomy } from "@/api";
import { useContinueSession } from "@/lib/daemon";
import { useUserSettings } from "@/lib/settings-context";

/** Continua uma sessão local da CLI como tarefa do daemon, com uma nova instrução. */
export function ContinueSessionDialog({ agent, sessionId, cwd }: { agent: AgentKind; sessionId: string; cwd: string }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const settings = useUserSettings();
  const [open, setOpen] = useState(false);
  const [prompt, setPrompt] = useState("");
  const [autonomy, setAutonomy] = useState<Autonomy>(settings.autonomy);
  const [error, setError] = useState<string | null>(null);
  const start = useContinueSession();

  const submit = async () => {
    if (!prompt.trim() || start.isPending) return;
    setError(null);
    try {
      const task = await start.mutateAsync({ agent, sessionId, prompt, autonomy });
      setOpen(false);
      setPrompt("");
      void navigate({ to: "/tasks/$taskId", params: { taskId: task.id } });
    } catch (e) {
      setError(e instanceof Error ? e.message : "");
    }
  };

  return (
    <Dialog open={open} onOpenChange={(next) => {
      if (next) {
        setAutonomy(settings.autonomy);
        setError(null);
      }
      setOpen(next);
    }}>
      <DialogTrigger>
        <PlayIcon aria-hidden /> {t("session.continue")}
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="flex w-[min(36rem,calc(100vw-2rem))] flex-col gap-4">
        <form className="flex flex-col gap-4" onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}>
          <div className="space-y-1">
            <DialogTitle className="text-lg font-semibold">{t("session.continueTitle")}</DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">
              {t("session.continueDescription", { cwd })}
            </DialogDescription>
          </div>
          <Field>
            <FieldLabel>{t("delegate.autonomy")}</FieldLabel>
            <SegmentedControl value={autonomy} onValueChange={(v) => (v === "read_only" || v === "edit") && setAutonomy(v)}>
              <SegmentedControlIndicator />
              <SegmentedControlItem value="read_only">{t("delegate.autonomy.read_only")}</SegmentedControlItem>
              <SegmentedControlItem value="edit">{t("delegate.autonomy.edit")}</SegmentedControlItem>
            </SegmentedControl>
          </Field>
          <Field invalid={error != null}>
            <FieldLabel>{t("session.continuePrompt")}</FieldLabel>
            <Textarea autoFocus rows={5} value={prompt} onValueChange={setPrompt} submitShortcut="mod+enter" required />
            {error !== null
              ? <FieldError match>{error || t("session.continueError")}</FieldError>
              : <FieldDescription>{t("session.continueHint")}</FieldDescription>}
          </Field>
          <div className="flex justify-end gap-2">
            <DialogClose>{t("projects.cancel")}</DialogClose>
            <Button type="submit" disabled={!prompt.trim() || start.isPending} className="bg-primary text-primary-fg border-primary">
              <SendIcon aria-hidden /> {t("session.continueSubmit")}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
