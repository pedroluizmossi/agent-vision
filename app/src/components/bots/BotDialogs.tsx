import { Suspense, lazy, useRef, useState } from "react";
import { toast } from "@ui-sdk/react/toast";
import { useQueryClient } from "@tanstack/react-query";
import { api, type Bot, type Schedule } from "@/api";
import type { BotTemplateId } from "@/lib/bots";
import type { WizardStep } from "@/components/bots/BotWizard";
import { BOT_TEMPLATES } from "@/lib/bots";
import { useDialogAction } from "@/lib/actions";
import { keys } from "@/lib/daemon";
import { emptySchedule } from "@/lib/schedules";

// Os diálogos dos bots carregam só quando um comando pede: ficam fora do pedaço principal do bundle.
const BotWizard = lazy(() => import("@/components/bots/BotWizard").then((m) => ({ default: m.BotWizard })));
const AskBotDialog = lazy(() => import("@/components/bots/AskBotDialog").then((m) => ({ default: m.AskBotDialog })));
const ScheduleDialog = lazy(() => import("@/components/bots/ScheduleDialog").then((m) => ({ default: m.ScheduleDialog })));

type Wizard = { n: number; bot: Bot | null; template?: BotTemplateId; projectId?: string; presetId?: string; step?: WizardStep };
type Ask = { n: number; botId?: string; prompt?: string; projectId?: string; droppedAttachments?: number; onSent?: () => void };
type ScheduleEdit = { n: number; editing: Schedule | null; botId?: string; projectId?: string };

const field = (payload: unknown, key: string) => {
  const value = (payload as Record<string, unknown> | undefined)?.[key];
  return typeof value === "string" && value ? value : undefined;
};
const count = (payload: unknown, key: string) => {
  const value = (payload as Record<string, unknown> | undefined)?.[key];
  return typeof value === "number" && value > 0 ? value : undefined;
};
const callback = (payload: unknown, key: string) => {
  const value = (payload as Record<string, unknown> | undefined)?.[key];
  return typeof value === "function" ? (value as () => void) : undefined;
};

/**
 * Escuta os comandos `bot-wizard` (`{ template?, botId?, projectId?, presetId?, step? }`), `bot-run` (`{ botId?, prompt?, projectId? }`) e
 * `schedule-edit` (`{ scheduleId?, botId?, projectId? }`) e abre o diálogo pedido. Cada abertura monta o diálogo de novo (`key`), com o
 * estado limpo.
 */
export function BotDialogs() {
  const qc = useQueryClient();
  const [wizard, setWizard] = useState<Wizard | null>(null);
  const [ask, setAsk] = useState<Ask | null>(null);
  const [schedule, setSchedule] = useState<ScheduleEdit | null>(null);
  const counter = useRef(0);
  const next = () => ++counter.current;

  // O bot ou o agendamento vem do cache quando a tela já o tem; senão, do daemon.
  const fetchBot = (id: string) => qc.fetchQuery({ queryKey: keys.bot(id), queryFn: () => api.bot(id) });
  const fetchSchedules = () => qc.fetchQuery({ queryKey: keys.schedules, queryFn: () => api.schedules() });

  // Sem aviso, o clique em Editar pareceria não ter feito nada.
  const failed = (error: Error) => void toast.error(error.message);

  useDialogAction("bots.new", (payload) => {
    const botId = field(payload, "botId");
    const template = BOT_TEMPLATES.find((id) => id === field(payload, "template"));
    const step = field(payload, "step") === "triggers" ? "triggers" : undefined;
    const n = next();
    if (!botId) {
      setWizard({ n, bot: null, template, projectId: field(payload, "projectId"), presetId: field(payload, "presetId") });
      return;
    }
    void fetchBot(botId).then((bot) => setWizard({ n, bot, step }), failed);
  });
  useDialogAction("bots.run", (payload) =>
    setAsk({
      n: next(),
      botId: field(payload, "botId"),
      prompt: field(payload, "prompt"),
      projectId: field(payload, "projectId"),
      droppedAttachments: count(payload, "droppedAttachments"),
      onSent: callback(payload, "onSent"),
    }));
  useDialogAction("schedules.new", (payload) => {
    const scheduleId = field(payload, "scheduleId");
    const botId = field(payload, "botId");
    const projectId = field(payload, "projectId");
    const n = next();
    if (!scheduleId) {
      setSchedule({ n, editing: null, botId, projectId });
      return;
    }
    void fetchSchedules().then((list) => {
      const found = list.find((s) => s.id === scheduleId);
      if (found) setSchedule({ n, editing: found });
    }, failed);
  });

  return (
    <Suspense fallback={null}>
      {wizard && (
        <BotWizard key={wizard.n} open bot={wizard.bot} template={wizard.template} projectId={wizard.projectId} presetId={wizard.presetId}
          initialStep={wizard.step}
          onClose={() => setWizard(null)} />
      )}
      {ask && <AskBotDialog key={ask.n} open botId={ask.botId} prompt={ask.prompt} projectId={ask.projectId}
        droppedAttachments={ask.droppedAttachments} onSent={ask.onSent} onClose={() => setAsk(null)} />}
      {schedule && (
        <ScheduleDialog
          key={schedule.n}
          open
          editing={schedule.editing}
          initial={schedule.botId
            ? emptySchedule({ kind: "bot", bot_id: schedule.botId, prompt: "" })
            : schedule.projectId ? emptySchedule({ kind: "task", project_id: schedule.projectId, preset_id: null, prompt: "" }) : undefined}
          onClose={() => setSchedule(null)}
        />
      )}
    </Suspense>
  );
}
