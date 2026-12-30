// O companheiro do campo da conversa: o robozinho, os blocos do turno e os subagentes. Só desenho: quem fala com o leitor de
// tela é a linha de estado. As animações ficam em `styles/companion.css`.
import { useEffect, useMemo, useState, type ReactNode } from "react";
import type { UIMessage } from "@tanstack/ai";
import { FilePenIcon, FileTextIcon, GlobeIcon, SearchIcon, TerminalIcon, WrenchIcon, XIcon, type LucideIcon } from "lucide-react";
import type { Task } from "@/api";
import { AGENT_BRAND } from "@/lib/brands";
import { companionMood, companionTrail, type CompanionMood } from "@/lib/companion";
import { count } from "@/lib/format";
import type { TurnStatus } from "@/lib/turn-status";
import type { WorkKind } from "@/lib/work-summary";

const BLOCKS = 8;
const HELPERS = 3;
const PARTY_MS = 2600;

const BLOCK_ICON: Record<WorkKind, LucideIcon> = {
  command: TerminalIcon, edit: FilePenIcon, read: FileTextIcon, search: SearchIcon, web: GlobeIcon, thinking: WrenchIcon, other: WrenchIcon,
};

const STEEL = "#7E8AA3";
const SHELL = "#C3CBDA";
const SHADE = "#A3AEC4";
const INK = "#1D2130";

type Eyes = "open" | "up" | "down" | "big" | "happy" | "dizzy" | "calm";
type Mouth = "smile" | "flat" | "o" | "grin" | "wave" | "sad";

const EYE: Record<Eyes, (x: number) => ReactNode> = {
  open: (x) => <><circle cx={x} cy="32" r="4.3" fill="currentColor" /><circle cx={x + 1.5} cy="30.5" r="1.4" fill="#fff" /></>,
  up: (x) => <><circle cx={x + 2} cy="28.5" r="4.3" fill="currentColor" /><circle cx={x + 3.6} cy="27" r="1.4" fill="#fff" /></>,
  down: (x) => <path d={`M${x - 4.3} 33a4.3 4.3 0 0 0 8.6 0Z`} fill="currentColor" />,
  big: (x) => <><circle cx={x} cy="31" r="5.8" fill="currentColor" /><circle cx={x + 2} cy="29" r="2" fill="#fff" /></>,
  happy: (x) => <path d={`M${x - 4.5} 33.5Q${x} 26 ${x + 4.5} 33.5`} strokeWidth="2.8" />,
  dizzy: (x) => <path d={`M${x - 3.4} 28l6.8 6.8M${x + 3.4} 28l-6.8 6.8`} strokeWidth="2.6" />,
  calm: (x) => <path d={`M${x - 4.5} 30.5Q${x} 35.5 ${x + 4.5} 30.5`} strokeWidth="2.6" />,
};

const MOUTH: Record<Mouth, ReactNode> = {
  smile: <path d="M28 39Q32 42.4 36 39" strokeWidth="2.2" />,
  flat: <path d="M29 40H35" strokeWidth="2.2" />,
  o: <circle cx="32" cy="40.5" r="2.3" fill="currentColor" />,
  grin: <path d="M27.5 38H36.5Q35.5 43.6 32 43.6Q28.5 43.6 27.5 38Z" fill="currentColor" />,
  wave: <path d="M27.5 40.5q2.2-2.6 4.5 0t4.5 0" strokeWidth="2" />,
  sad: <path d="M28 41.5Q32 38 36 41.5" strokeWidth="2.2" />,
};

type Point = readonly [number, number];
interface Pose {
  eyes: Eyes;
  mouth: Mouth;
  left?: Point;
  right?: Point;
  /** O que ele segura, na frente do corpo. */
  held?: ReactNode;
  /** O que fica no cenário, fora do balanço do corpo. */
  scene?: ReactNode;
}

const Dots = () => (
  <g>
    <circle cx="61" cy="15" r="2" fill="var(--ui-muted-foreground)" />
    <rect x="65" y="-2" width="31" height="15" rx="7.5" fill="var(--ui-muted-foreground)" />
    {[73, 80.5, 88].map((x) => <circle key={x} cx={x} cy="5.5" r="2.2" fill="var(--ui-background)" className="av-companion-blink" />)}
  </g>
);

const Stars = ({ at }: { at: Point[] }) => at.map(([x, y]) => (
  <path key={x} d={`M${x} ${y - 5}l1.5 3.5 3.5 1.5-3.5 1.5-1.5 3.5-1.5-3.5-3.5-1.5 3.5-1.5Z`} fill="var(--av-companion-spark)" className="av-companion-blink" />
));

const POSES: Record<CompanionMood, Pose> = {
  thinking: { eyes: "up", mouth: "flat", right: [42, 53], scene: <Dots /> },
  writing: {
    eyes: "down", mouth: "smile", left: [18, 69], right: [46, 69],
    held: <><path d="M15 71L18 55H46L49 71Z" fill="#3B465C" /><rect x="10" y="70" width="44" height="4" rx="2" fill="#5F6A83" /><circle cx="32" cy="63" r="2.4" fill="var(--brand)" /></>,
    scene: <g stroke="var(--ui-muted-foreground)" strokeWidth="3" strokeLinecap="round" className="av-companion-rise"><path d="M66 52H84" /><path d="M66 43H78" /><path d="M66 34H88" /></g>,
  },
  reading: {
    eyes: "open", mouth: "o", right: [51, 68],
    held: <g className="av-companion-look"><path d="M53 57L50 68" stroke="var(--av-companion-spark)" strokeWidth="4.4" strokeLinecap="round" /><circle cx="57" cy="48" r="10" fill="#BFE6FF" fillOpacity=".4" stroke="var(--av-companion-spark)" strokeWidth="3.4" /></g>,
    scene: <><rect x="73" y="54" width="22" height="29" rx="3" fill="#F7F4EF" stroke={STEEL} /><path d="M78 62H90M78 68H90M78 74H86" stroke={STEEL} strokeWidth="2" /></>,
  },
  command: {
    eyes: "down", mouth: "grin", right: [46, 66],
    held: (
      <g className="av-companion-hit">
        <path d="M53 60L62 38" stroke="#A9793F" strokeWidth="4" strokeLinecap="round" />
        <rect x="52" y="29" width="21" height="11" rx="3" fill="#66728F" transform="rotate(22 62 35)" />
        <circle cx="54" cy="58" r="3.9" fill={SHELL} />
      </g>
    ),
    scene: <><rect x="72" y="61" width="22" height="22" rx="4" fill="var(--ui-muted)" stroke="var(--ui-muted-foreground)" strokeWidth="2" /><path d="M78 68l4 4-4 4M85 76h4" fill="none" stroke="var(--ui-foreground)" strokeWidth="2" strokeLinecap="round" /></>,
  },
  working: { eyes: "open", mouth: "smile" },
  asking: {
    eyes: "big", mouth: "grin", right: [67, 44],
    scene: <><path d="M75 28L70 37L83 28Z" fill="var(--color-waiting)" /><rect x="70" y="2" width="26" height="27" rx="9" fill="var(--color-waiting)" /><path d="M79 12.5a4.2 4.2 0 1 1 5.6 4c-1.2.5-1.6 1.2-1.6 2.4M83 23.6v.2" fill="none" stroke="var(--ui-background)" strokeWidth="3" strokeLinecap="round" /></>,
  },
  background: {
    eyes: "calm", mouth: "smile", right: [50, 66],
    held: <path d="M50 66L84 34" stroke="#A9793F" strokeWidth="3" strokeLinecap="round" />,
    scene: <><path d="M84 34V80" stroke="var(--ui-muted-foreground)" /><ellipse cx="84" cy="82" rx="13" ry="3.4" fill="var(--color-running)" className="av-companion-blink" /></>,
  },
  retry: { eyes: "dizzy", mouth: "wave", scene: <Stars at={[[4, 8], [60, 8], [70, 20]]} /> },
  done: { eyes: "happy", mouth: "grin", left: [-3, 44], right: [67, 44], scene: <Stars at={[[-6, 20], [80, 14], [88, 44], [74, 66]]} /> },
  failed: { eyes: "open", mouth: "sad" },
  resting: { eyes: "calm", mouth: "smile" },
};

const Arm = ({ from, to: [x, y] }: { from: number; to: Point }) => (
  <>
    <path d={`M${from} 63Q${(from + x) / 2 + (x > from ? 2 : -2)} ${(63 + y) / 2 + 3} ${x} ${y}`} fill="none" stroke={STEEL} strokeWidth="5" strokeLinecap="round" />
    <circle cx={x} cy={y} r="3.9" fill={SHELL} />
  </>
);

export function Companion({ mood, small = false }: { mood: CompanionMood; small?: boolean }) {
  const { eyes, mouth, left = [12, 72], right = [52, 72], held, scene } = POSES[mood];
  return (
    <svg aria-hidden viewBox={small ? "2 0 60 86" : "-12 -4 110 90"} data-mood={mood} className={small ? "av-companion h-7 shrink-0" : "av-companion h-13 shrink-0"}>
      <ellipse cx="32" cy="84" rx="19" ry="2" fill="#000" opacity=".2" />
      {!small && scene}
      <g className="av-companion-body">
        <path d="M26 74V80M38 74V80" stroke={STEEL} strokeWidth="5.5" strokeLinecap="round" />
        <path d="M22.5 82H28M36 82H41.5" stroke="#5F6A83" strokeWidth="4.6" strokeLinecap="round" />
        <Arm from={20} to={left} />
        <rect x="18.5" y="55" width="27" height="21" rx="8" fill={SHADE} />
        <circle cx="32" cy="66.5" r="4" fill="var(--brand)" />
        <path d="M32 15V9" stroke={STEEL} strokeWidth="3.5" strokeLinecap="round" />
        <circle cx="32" cy="6" r="4.7" fill="var(--brand)" />
        <rect x="4" y="26" width="9" height="14" rx="4" fill={STEEL} />
        <rect x="51" y="26" width="9" height="14" rx="4" fill={STEEL} />
        <rect x="8.5" y="14" width="47" height="43" rx="14" fill={SHELL} />
        <path d="M8.5 43C13 49 51 49 55.5 43C55.5 51 49.7 57 42 57H22C14.3 57 8.5 51 8.5 43Z" fill={SHADE} />
        <rect x="14" y="21" width="36" height="26" rx="10" fill={INK} />
        <g className="av-companion-face" fill="none" stroke="currentColor" strokeWidth="0" strokeLinecap="round">
          {EYE[eyes](24)}{EYE[eyes](40)}{MOUTH[mouth]}
        </g>
        {small || mood !== "command" ? <g className={mood === "asking" ? "av-companion-wave" : undefined}><Arm from={44} to={right} /></g> : null}
        {!small && held}
      </g>
    </svg>
  );
}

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
export function CompanionStage({ task, line, messages, asking, helpers, children }: {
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
  const party = useParty(task);
  const mood = party ? "done" : companionMood(task.status, line, asking);
  const trail = useMemo(() => companionTrail(messages, task.started_at), [messages, task.started_at]);
  const hidden = trail.length - BLOCKS;
  return (
    <div className="@container -mb-2" data-companion={mood}>
      <div data-brand={AGENT_BRAND[task.agent]} className="flex h-13 items-end gap-2">
        {trail.length > 0 && (
          <div aria-hidden className="hidden shrink-0 items-end gap-0.5 @2xl:flex">
            {hidden > 0 && <span className="text-muted-fg me-1 text-xs leading-5 tabular-nums">+{count(hidden)}</span>}
            {trail.slice(-BLOCKS).map((block) => {
              const Icon = block.failed ? XIcon : BLOCK_ICON[block.kind];
              return (
                <span key={block.id} data-block={block.failed ? "failed" : block.kind} className="av-companion-block flex size-5 items-center justify-center rounded-sm border">
                  <Icon className="size-3" />
                </span>
              );
            })}
          </div>
        )}
        <Companion mood={mood} />
        {helpers > 0 && (
          <div aria-hidden className="flex shrink-0 items-end">
            {Array.from({ length: Math.min(helpers, HELPERS) }, (_, i) => <Companion key={i} mood="working" small />)}
            {helpers > HELPERS && <span className="text-muted-fg ms-0.5 text-xs leading-5 tabular-nums">+{count(helpers - HELPERS)}</span>}
          </div>
        )}
        {children && <div className="av-companion-bubble border-line relative mb-3 min-w-0 flex-1 rounded-md border px-2">{children}</div>}
      </div>
    </div>
  );
}
