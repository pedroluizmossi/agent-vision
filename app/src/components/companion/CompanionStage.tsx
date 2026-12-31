// A faixa do companheiro em cima do campo da conversa: ele, os blocos do turno e os subagentes.
import { useEffect, useMemo, useState, type ReactNode } from "react";
import type { UIMessage } from "@tanstack/ai";
import { FilePenIcon, FileTextIcon, GlobeIcon, SearchIcon, TerminalIcon, WrenchIcon, XIcon, type LucideIcon } from "lucide-react";
import type { Task } from "@/api";
import { AGENT_BRAND } from "@/lib/brands";
import { companionMood, companionTrail, groupTrail, mascotOf } from "@/lib/companion";
import { count } from "@/lib/format";
import { useUserSettings } from "@/lib/settings-context";
import type { TurnStatus } from "@/lib/turn-status";
import type { CompanionChoice } from "@/lib/user-settings";
import type { WorkKind } from "@/lib/work-summary";
import { SkinCompanion } from "./SkinCompanion";

const BLOCKS = 8;
const HELPERS = 3;
const PARTY_MS = 2600;

const BLOCK_ICON: Record<WorkKind, LucideIcon> = {
  command: TerminalIcon, edit: FilePenIcon, read: FileTextIcon, search: SearchIcon, web: GlobeIcon, thinking: WrenchIcon, other: WrenchIcon,
};

/** Verdadeiro por um instante quando o turno que o usuário viu rodar acaba bem. Abrir uma conversa pronta não comemora. */
function useParty(task: Task) {
  const [seen, setSeen] = useState({ id: task.id, status: task.status, party: false });
  if (seen.id !== task.id || seen.status !== task.status) {
    const ended = task.status === "completed" || task.status === "review";
    setSeen({ id: task.id, status: task.status, party: seen.id === task.id && seen.status === "running" && ended });
  }
  useEffect(() => {
    if (!seen.party) return;
    const timer = setTimeout(() => setSeen((now) => ({ ...now, party: false })), PARTY_MS);
    return () => clearTimeout(timer);
  }, [seen.party]);
  return seen.party;
}

/** A faixa em cima do campo. A altura é fixa e ele não sai dali: começar ou acabar um turno não mexe na conversa. */
export function CompanionStage({ choice, task, line, messages, asking, helpers, children }: {
  choice: Exclude<CompanionChoice, "off">;
  task: Task;
  line: TurnStatus | null;
  messages: ReadonlyArray<UIMessage>;
  /** Há uma pergunta aberta com a tarefa parada. */
  asking: boolean;
  /** Quantos subagentes trabalham agora. */
  helpers: number;
  /** A linha de estado, que vira a fala dele. */
  children?: ReactNode;
}) {
  const { liveSkin, cliMascots } = useUserSettings();
  const mascot = mascotOf(choice, task.agent, cliMascots);
  const party = useParty(task);
  const mood = party ? "done" : companionMood(task.status, line, asking);
  const { groups, hidden } = useMemo(() => groupTrail(companionTrail(messages, task.started_at), BLOCKS), [messages, task.started_at]);
  return (
    <div className="@container -mb-2" data-companion={mood}>
      <div data-brand={AGENT_BRAND[task.agent]} className="flex min-h-13 items-end gap-2">
        {groups.length > 0 && (
          <div aria-hidden className="hidden shrink-0 items-end gap-0.5 @2xl:flex">
            {hidden > 0 && <span className="text-muted-fg me-1 text-xs leading-5 tabular-nums">+{count(hidden)}</span>}
            {groups.map((block) => {
              const Icon = block.failed ? XIcon : BLOCK_ICON[block.kind];
              return (
                <span key={block.id} data-block={block.failed ? "failed" : block.kind} className="av-companion-block flex h-5 min-w-5 items-center justify-center gap-0.5 rounded-sm border px-[3px] text-[11px] tabular-nums">
                  <Icon className="size-3 shrink-0" />{block.count > 1 && count(block.count)}
                </span>
              );
            })}
          </div>
        )}
        <SkinCompanion skin={liveSkin} mascot={mascot} mood={mood} />
        {helpers > 0 && (
          <div aria-hidden className="flex shrink-0 items-end">
            {Array.from({ length: Math.min(helpers, HELPERS) }, (_, i) => <SkinCompanion key={i} skin={liveSkin} mascot={mascot} mood="working" small />)}
            {helpers > HELPERS && <span className="text-muted-fg ms-0.5 text-xs leading-5 tabular-nums">+{count(helpers - HELPERS)}</span>}
          </div>
        )}
        {children && <div className="av-companion-bubble border-line relative mb-3 min-w-0 flex-1 rounded-md border px-2">{children}</div>}
      </div>
    </div>
  );
}
