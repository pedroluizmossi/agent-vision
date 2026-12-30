// O Mundo do Ao vivo, em palavras: que terrenos existem, quem está em cada um e o que faz. Não sabe nada de desenho; a cara
// é do pacote visual (`lib/skins.ts`).
import { isSettled, type ActiveSession, type AgentKind, type Task } from "@/api";
import { nodeKey } from "@/lib/comms";
import type { CompanionMood } from "@/lib/companion";
import type { LiveHelper, LiveTeam } from "@/lib/live-board";
import { taskName } from "@/lib/task-name";

export type PlotState = "waiting" | "retry" | "running" | "queued" | "done";

export interface WorldActor {
  key: string;
  agent: AgentKind;
  name: string | null;
  /** `null`: trabalha, e o gesto sai da última coisa que ele fez. */
  mood: CompanionMood | null;
  open: { kind: "task" | "session"; id: string };
  task?: Task;
}

export interface WorldPlot {
  key: string;
  kind: "team" | "session" | "finished";
  state: PlotState;
  /** `null` no de quem terminou, que não é de uma tarefa só. */
  title: string | null;
  /** O primeiro é quem começou a equipe. */
  actors: WorldActor[];
  helpers: LiveHelper[];
  session?: ActiveSession;
}

const taskActor = (task: Task, waits: (task: Task) => boolean): WorldActor => ({
  key: nodeKey({ kind: "task", id: task.id }), agent: task.agent, name: taskName(task), task, open: { kind: "task", id: task.id },
  mood: waits(task) || task.status === "blocked" ? "asking"
    : task.status === "running" ? (task.waiting === "background" ? "background" : task.retry ? "retry" : null)
    : task.status === "failed" ? "failed" : "resting",
});

const stateOf = (actors: WorldActor[]): PlotState => {
  const has = (test: (actor: WorldActor) => boolean) => actors.some(test);
  if (has(({ mood }) => mood === "asking")) return "waiting";
  if (has(({ mood }) => mood === "retry")) return "retry";
  return has(({ task }) => task?.status === "running") ? "running" : "queued";
};

export function liveWorld({ teams, sessions, finished, helpers, waits }: {
  teams: readonly LiveTeam[];
  sessions: readonly ActiveSession[];
  finished: readonly Task[];
  helpers: readonly LiveHelper[];
  /** A tarefa está parada esperando o usuário. */
  waits: (task: Task) => boolean;
}): WorldPlot[] {
  const plots = teams.map(({ root, members }): WorldPlot => {
    // Quem ainda trabalha vem antes: se faltar lugar no terreno, some primeiro quem já acabou.
    const rest = members.map(({ task }) => task).sort((a, b) => Number(isSettled(a.status)) - Number(isSettled(b.status)));
    const actors = [root, ...rest].map((task) => taskActor(task, waits));
    const here = new Set(actors.map((actor) => actor.key));
    return {
      key: actors[0]!.key, kind: "team", title: taskName(root), actors, state: stateOf(actors),
      helpers: helpers.filter((helper) => helper.active && here.has(helper.parent)),
    };
  });
  for (const session of sessions) {
    const key = nodeKey({ kind: "session", agent: session.agent, id: session.id });
    const busy = session.phase === "running" || session.phase === "background";
    plots.push({
      key, kind: "session", title: session.title, session, state: busy ? "running" : "queued",
      actors: [{
        key, agent: session.agent, name: session.title, open: { kind: "session", id: session.id },
        mood: session.phase === "background" ? "background" : session.phase === "running" ? "working" : "resting",
      }],
      helpers: helpers.filter((helper) => helper.active && helper.parent === key),
    });
  }
  if (finished.length > 0) {
    plots.push({ key: "finished", kind: "finished", state: "done", title: null, actors: finished.map((task) => taskActor(task, waits)), helpers: [] });
  }
  return plots;
}

const PER_ROW = 3;

/** O centro do topo de cada terreno, em fileiras embaixo da casa do usuário. O do meio desce um pouco, e as trilhas não se cruzam. */
export function worldLayout(keys: readonly string[], cell: { width: number; height: number; top: number }): Map<string, { x: number; y: number }> {
  return new Map(keys.map((key, i) => {
    const row = Math.floor(i / PER_ROW);
    const inRow = Math.min(PER_ROW, keys.length - row * PER_ROW);
    const column = i % PER_ROW;
    const middle = inRow === PER_ROW && column === 1;
    return [key, { x: (column - (inRow - 1) / 2) * cell.width, y: cell.top + row * cell.height + (middle ? cell.height * 0.15 : 0) }];
  }));
}

type Point = { x: number; y: number };

/**
 * O facho do farol: da lâmpada até encostar dos dois lados da poça de luz no terreno. Com a lâmpada dentro da poça, sobra só a poça.
 */
export function beamPath(lamp: Point, pool: Point & { rx: number; ry: number }): string | null {
  // Numa escala em que a poça é um círculo, os lados do facho são as tangentes a ele.
  const flat = pool.ry / pool.rx;
  const dx = lamp.x - pool.x;
  const dy = (lamp.y - pool.y) / flat;
  const far = Math.hypot(dx, dy);
  if (far <= pool.rx) return null;
  const towards = Math.atan2(dy, dx);
  const open = Math.acos(pool.rx / far);
  const side = (angle: number) => `${(pool.x + Math.cos(angle) * pool.rx).toFixed(1)} ${(pool.y + Math.sin(angle) * pool.ry).toFixed(1)}`;
  return `M${lamp.x.toFixed(1)} ${lamp.y.toFixed(1)}L${side(towards - open)}L${side(towards + open)}Z`;
}
