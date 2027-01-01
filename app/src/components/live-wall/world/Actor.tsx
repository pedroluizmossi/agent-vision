// Um mascote no lugar dele: o gesto, o clique, o nome e as ações da tarefa.
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { AGENT_SHORT_LABEL, type Task } from "@/api";
import { TaskMenu } from "@/components/menus/TaskMenu";
import { PlainButton } from "@/components/PlainButton";
import { activityMood, type CompanionMood } from "@/lib/companion";
import { cx } from "@/lib/cx";
import { useTaskActivity } from "@/lib/daemon";
import { partyEnd, type WorldActor } from "@/lib/live-world";
import type { Skin, Spot } from "@/lib/skins";
import { useWorldMascots } from "@/lib/package-art";
import { hitBox, WorldMascot } from "./WorldMascot";

/** Verdadeiro logo depois de a tarefa acabar bem. O que acabou há mais tempo, ao abrir a tela, já descansa. */
function useParty(task: Task | undefined): boolean {
  const end = partyEnd(task);
  const [past, setPast] = useState(() => Date.now());
  useEffect(() => {
    if (end <= past) return;
    const timer = setTimeout(() => setPast(Date.now()), Math.max(0, end - Date.now()) + 10);
    return () => clearTimeout(timer);
  }, [end, past]);
  return end > past;
}

export function Actor({ skin, actor, from, at, selected, faded, onOpen, onPoint }: {
  skin: Skin;
  actor: WorldActor;
  /** Quem pediu, quando não foi quem começou a equipe. */
  from: string | null;
  at: Spot;
  selected: boolean;
  /** O ponteiro está em outra parte da equipe. */
  faded: boolean;
  onOpen: (open: WorldActor["open"]) => void;
  onPoint: (key: string | null) => void;
}) {
  const { t } = useTranslation();
  // A mesma consulta dos cartões do Canvas: o WebSocket a mantém em dia.
  const events = useTaskActivity(actor.task?.id ?? "", actor.mood == null && actor.task != null).data;
  const party = useParty(actor.task);
  const mood: CompanionMood = party ? "done" : actor.mood ?? activityMood(events);
  const look = useWorldMascots(skin)(actor.agent, { id: actor.open.id, turn: actor.task?.started_at });
  const hit = hitBox(look.sheet, at);
  const label = [actor.name || t("session.untitled"), AGENT_SHORT_LABEL[actor.agent], t(`live.world.mood.${mood}`), from && t("live.world.from", { name: from })].filter(Boolean).join(" · ");
  const face = (
    <PlainButton
      aria-label={label} title={label} aria-pressed={selected} data-mood={mood}
      onClick={() => onOpen(actor.open)}
      onPointerEnter={() => onPoint(actor.key)} onPointerLeave={() => onPoint(null)} onFocus={() => onPoint(actor.key)} onBlur={() => onPoint(null)}
      style={hit.button}
      className={cx("nodrag absolute cursor-pointer rounded-md transition-opacity", selected && "ring-primary ring-2", faded && "opacity-45")}
    >
      <span className="pointer-events-none absolute" style={hit.figure}><WorldMascot look={look} agent={actor.agent} mood={mood} /></span>
    </PlainButton>
  );
  return actor.task ? <TaskMenu task={actor.task}>{face}</TaskMenu> : face;
}
