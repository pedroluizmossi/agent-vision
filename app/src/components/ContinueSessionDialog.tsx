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
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Textarea } from "@ui-sdk/react/textarea";
import { PlayIcon, SendIcon } from "lucide-react";
import { AGENT_LABEL, type AgentKind, type Autonomy } from "@/api";
import { conversationRoute } from "@/lib/chats";
import { useAgents, useContinueSession } from "@/lib/daemon";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useUserSettings } from "@/lib/settings-context";

type Target = "chat" | "task";

/**
 * Continua uma sessão local da CLI como chat ou tarefa do daemon, com uma nova instrução. Em "Continuar
 * com", a mesma CLI retoma a sessão; outra recebe o histórico dela como contexto (ADR 0049). `handoff` abre já
 * numa outra CLI instalada.
 */
export function ContinueSessionDialog({ agent, sessionId, cwd, onDismiss, handoff = false, background = false }: {
  onDismiss?: () => void; agent: AgentKind; sessionId: string; cwd: string; handoff?: boolean;
  /** A conversa de origem deixou algo em segundo plano, que segue rodando. */
  background?: boolean;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const settings = useUserSettings();
  const [open, setVisible] = useState(!!onDismiss);
  const setOpen = (next: boolean) => {
    setVisible(next);
    if (!next) onDismiss?.();
  };
  const [prompt, setPrompt] = useState(() => handoff ? t("session.handoffPrompt") : "");
  const [autonomy, setAutonomy] = useState<Autonomy>(settings.autonomy);
  const [error, setError] = useState<string | null>(null);
  // Onde continuar fica lembrado: é preferência de UI, não dado do daemon.
  const [target, setTarget] = usePersistentState<Target>("av.continueTarget", "chat");
  const start = useContinueSession();
  const agents = useAgents().data ?? [];
  const others = agents.filter((a) => a.available && a.kind !== agent);
  const [picked, setPicked] = useState<AgentKind | null>(null);
  const to: AgentKind = picked ?? (handoff ? others[0]?.kind ?? agent : agent);
  const moving = to !== agent;

  const submit = async () => {
    if (!prompt.trim() || start.isPending || (background && !moving)) return;
    setError(null);
    try {
      const task = await start.mutateAsync({ agent, sessionId, prompt, autonomy, chat: target === "chat", to });
      setOpen(false);
      setPrompt("");
      void navigate({ to: conversationRoute(task), params: { taskId: task.id }, search: (s) => s });
    } catch (e) {
      setError(e instanceof Error ? e.message : "");
    }
  };

  return (
    <Dialog open={open} onOpenChange={(next) => {
      if (next) {
        setPicked(null);
        setAutonomy(settings.autonomy);
        setError(null);
      }
      setOpen(next);
    }}>
      {!onDismiss && <DialogTrigger>
        <PlayIcon aria-hidden /> {t("session.continue")}
      </DialogTrigger>}
      <DialogBackdrop />
      <DialogContent className="modal-sm">
        <form className="flex flex-col gap-4" onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}>
          <div className="space-y-1">
            <DialogTitle className="text-lg font-semibold">{t(moving ? "session.handoffTitle" : "session.continueTitle")}</DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">
              {t(moving ? "session.handoffDescription" : "session.continueDescription", { cwd })}
            </DialogDescription>
          </div>
          <Field>
            <FieldLabel>{t("session.continueWith")}</FieldLabel>
            <Select
              value={to}
              onValueChange={(value) => typeof value === "string" && setPicked(value as AgentKind)}
              items={[...(background ? [] : [agent]), ...others.map((a) => a.kind)].map((kind) => ({ value: kind, label: AGENT_LABEL[kind] }))}
            >
              <SelectTrigger aria-label={t("session.continueWith")} className="justify-between">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {/* Com a conversa de origem ainda de pé, seriam dois processos na mesma sessão. */}
                {!background && <SelectItem value={agent}>{t("session.continueSame", { agent: AGENT_LABEL[agent] })}</SelectItem>}
                {others.map((a) => <SelectItem key={a.kind} value={a.kind}>{AGENT_LABEL[a.kind]}</SelectItem>)}
              </SelectContent>
            </Select>
            <FieldDescription>{t(moving ? "session.handoffHint" : "session.resumeHint", { agent: AGENT_LABEL[agent] })}</FieldDescription>
          </Field>
          <Field>
            <FieldLabel>{t("session.continueTarget")}</FieldLabel>
            <SegmentedControl value={target} onValueChange={(v) => (v === "chat" || v === "task") && setTarget(v)}>
              <SegmentedControlIndicator />
              <SegmentedControlItem value="chat">{t("session.continueTarget.chat")}</SegmentedControlItem>
              <SegmentedControlItem value="task">{t("session.continueTarget.task")}</SegmentedControlItem>
            </SegmentedControl>
          </Field>
          <Field>
            <FieldLabel>{t("delegate.autonomy")}</FieldLabel>
            <SegmentedControl value={autonomy} onValueChange={(v) => (v === "read_only" || v === "full") && setAutonomy(v)}>
              <SegmentedControlIndicator />
              <SegmentedControlItem value="read_only">{t("delegate.autonomy.read_only")}</SegmentedControlItem>
              <SegmentedControlItem value="full">{t("delegate.autonomy.full")}</SegmentedControlItem>
            </SegmentedControl>
          </Field>
          <Field invalid={error != null}>
            <FieldLabel>{t("session.continuePrompt")}</FieldLabel>
            <Textarea autoFocus rows={5} value={prompt} onValueChange={setPrompt} submitShortcut="mod+enter" required />
            {error !== null
              ? <FieldError match>{error || t("session.continueError")}</FieldError>
              : <FieldDescription>{t("session.continueHint")}</FieldDescription>}
          </Field>
          {moving && background && <p role="note" className="border-line bg-muted rounded-md border px-3 py-2 text-xs">{t("session.handoffBackground", { agent: AGENT_LABEL[agent] })}</p>}
          <div className="flex justify-end gap-2">
            <DialogClose>{t("projects.cancel")}</DialogClose>
            <Button type="submit" disabled={!prompt.trim() || start.isPending || (background && !moving)} className="bg-primary text-primary-fg border-primary">
              <SendIcon aria-hidden /> {t("session.continueSubmit")}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
