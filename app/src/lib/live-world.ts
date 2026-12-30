// O Mundo do Ao vivo, em palavras: que terrenos existem, quem está em cada um e o que faz. Não sabe nada de desenho; a cara
// é do pacote visual (`lib/skins.ts`).
import { isSettled, succeeded, type ActiveSession, type AgentKind, type Project, type Task, type CommsTree } from "@/api";
import { lastSent, nodeKey } from "@/lib/comms";
import type { CompanionMood } from "@/lib/companion";
import type { LiveHelper, LiveTeam } from "@/lib/live-board";
import { taskName } from "@/lib/task-name";

export type PlotState = "waiting" | "stalled" | "retry" | "running" | "queued" | "done";

export interface WorldActor {
  key: string;
  agent: AgentKind;
  name: string | null;
  /** `null`: trabalha, e o gesto sai da última coisa que ele fez. */
  mood: CompanionMood | null;
  open: { kind: "task" | "session"; id: string };
  /** A chave de quem delegou, se está na mesma equipe. */
  parent: string | null;
  task?: Task;
}

type Signals = {
  /** A tarefa está parada esperando o usuário. */
  waits: (task: Task) => boolean;
  /** Roda, mas passou do limite sem dar sinal. */
  stalled: (task: Task) => boolean;
};

export interface WorldPlot {
  key: string;
  kind: "team" | "session" | "finished";
  state: PlotState;
  /** `null` no de quem terminou, que não é de uma tarefa só. */
  title: string | null;
  /** De que projeto é, para a ilha ter a cara dele; `null` fora dos projetos e no de quem terminou. */
  project: string | null;
  /** O primeiro é quem começou a equipe. */
  actors: WorldActor[];
  helpers: LiveHelper[];
  /** A última mensagem da equipe. */
  mail: WorldMail | null;
  session?: ActiveSession;
}

export interface WorldMail {
  id: string;
  /** A chave de quem mandou e a de quem recebe; `null` se não se sabe. */
  from: string | null;
  to: string | null;
  at: number;
}

function mailOf(tree: CommsTree | undefined): WorldMail | null {
  const last = lastSent(tree?.messages ?? []);
  return last && { id: last.id, from: last.from && nodeKey(last.from), to: last.to && nodeKey(last.to), at: Date.parse(last.sent_at!) };
}

const taskActor = (task: Task, { waits, stalled }: Signals, parent: string | null = null): WorldActor => ({
  parent,
  key: nodeKey({ kind: "task", id: task.id }), agent: task.agent, name: taskName(task), task, open: { kind: "task", id: task.id },
  mood: waits(task) || task.status === "blocked" ? "asking"
    : task.status === "running" ? (task.retry ? "retry" : stalled(task) ? "stalled" : task.waiting === "background" ? "background" : null)
    : task.status === "failed" ? "failed" : "resting",
});

/** Por quanto tempo quem acabou bem comemora, antes de descansar: dá tempo de a ilha dele chegar em "Terminou agora". */
export const PARTY_MS = 6000;
/** Quando a festa de uma tarefa acaba; 0 se ela não tem o que comemorar. */
export const partyEnd = (task: Pick<Task, "status" | "finished_at"> | undefined): number =>
  task && succeeded(task.status) && task.finished_at ? Date.parse(task.finished_at) + PARTY_MS : 0;

const rank = ({ mood, task }: WorldActor) => mood === "asking" ? 0 : mood === "retry" || mood === "failed" || mood === "stalled" ? 1 : task && isSettled(task.status) ? 3 : 2;

const stateOf = (actors: WorldActor[]): PlotState => {
  const has = (test: (actor: WorldActor) => boolean) => actors.some(test);
  if (has(({ mood }) => mood === "asking")) return "waiting";
  if (has(({ mood }) => mood === "stalled")) return "stalled";
  if (has(({ mood }) => mood === "retry")) return "retry";
  return has(({ task }) => task?.status === "running") ? "running" : "queued";
};

export function liveWorld({ teams, sessions, finished, helpers, trees, project, ...signals }: Signals & {
  teams: readonly LiveTeam[];
  sessions: readonly ActiveSession[];
  finished: readonly Task[];
  helpers: readonly LiveHelper[];
  /** As mensagens de cada equipe, pelo id de quem começou (`useCommsTrees`). */
  trees: Readonly<Record<string, CommsTree>>;
  /** O id do projeto de uma pasta. */
  project: (dir: string) => string | null;
}): WorldPlot[] {
  const plots = teams.map(({ root, members }): WorldPlot => {
    // Se faltar lugar no terreno, some primeiro quem já acabou, depois quem só trabalha. Quem espera o usuário fica sempre à vista.
    const team = new Set([root.id, ...members.map(({ task }) => task.id)]);
    // O pai que terminou num turno antigo não está aqui: o filho fica com quem começou.
    const from = (task: Task) => nodeKey({ kind: "task", id: task.parent_id && team.has(task.parent_id) ? task.parent_id : root.id });
    const rest = members.map(({ task }) => taskActor(task, signals, from(task))).sort((a, b) => rank(a) - rank(b));
    const actors = [taskActor(root, signals), ...rest];
    const here = new Set(actors.map((actor) => actor.key));
    return {
      key: actors[0]!.key, kind: "team", title: taskName(root), actors, state: stateOf(actors), project: project(root.origin_dir ?? root.cwd),
      helpers: helpers.filter((helper) => helper.active && here.has(helper.parent)), mail: mailOf(trees[root.id]),
    };
  });
  for (const session of sessions) {
    const key = nodeKey({ kind: "session", agent: session.agent, id: session.id });
    const busy = session.phase === "running" || session.phase === "background";
    plots.push({
      key, kind: "session", title: session.title, session, project: session.cwd ? project(session.cwd) : null, state: busy ? "running" : "queued",
      actors: [{
        key, parent: null, agent: session.agent, name: session.title, open: { kind: "session", id: session.id },
        mood: session.phase === "background" ? "background" : session.phase === "running" ? "working" : "resting",
      }],
      helpers: helpers.filter((helper) => helper.active && helper.parent === key), mail: null,
    });
  }
  if (finished.length > 0) {
    plots.push({ key: "finished", kind: "finished", state: "done", title: null, project: null, actors: finished.map((task) => taskActor(task, signals)), helpers: [], mail: null });
  }
  return plots;
}

/**
 * O centro do topo de cada terreno, em fileiras embaixo da casa do usuário. Cada um ocupa a própria largura, e os de uma fileira
 * se alinham por baixo, onde ficam o mar e as placas.
 */
export function worldLayout(plots: readonly { key: string; width: number; height: number }[], space: { top: number; x: number; y: number }, columns = 3): Map<string, Point> {
  const at = new Map<string, Point>();
  let top = space.top;
  for (let i = 0; i < plots.length; i += columns) {
    const row = plots.slice(i, i + columns);
    const tall = Math.max(...row.map((plot) => plot.height));
    let left = -(row.reduce((sum, plot) => sum + plot.width, 0) + space.x * (row.length - 1)) / 2;
    for (const plot of row) {
      at.set(plot.key, { x: left + plot.width / 2, y: top + tall - plot.height });
      left += plot.width + space.x;
    }
    top += tall + space.y;
  }
  return at;
}

export interface Box { x: number; y: number; width: number; height: number }

export interface View { columns: number; zoom: number; x: number; y: number }

const ZOOM = { most: 1, least: 0.45, step: 0.025 };
/** Colunas a tentar; empatadas no zoom, ganha a que vem antes. */
const COLUMNS = [3, 4, 2, 5, 6, 1];

/**
 * Em quantas colunas pôr os terrenos e de onde olhar para eles ficarem o maior possível sem entrar embaixo dos painéis. `boxes`
 * diz onde cada um fica com tantas colunas; `free` é a área útil da tela e `panels`, o que está por cima dela. `null`: nada coube.
 */
export function bestView(boxes: (columns: number) => readonly Box[], count: number, free: Box, panels: Box | null): View | null {
  let best: View | null = null;
  for (const columns of COLUMNS) {
    if (columns > Math.max(1, count) && columns !== 1) continue;
    const all = boxes(columns);
    const left = Math.min(...all.map((box) => box.x));
    const top = Math.min(...all.map((box) => box.y));
    const width = Math.max(...all.map((box) => box.x + box.width)) - left;
    const height = Math.max(...all.map((box) => box.y + box.height)) - top;
    const most = Math.min(ZOOM.most, free.width / width, free.height / height);
    for (let zoom = most; zoom >= ZOOM.least && zoom > (best?.zoom ?? 0) + ZOOM.step / 2; zoom -= ZOOM.step) {
      const spare = { x: free.width - width * zoom, y: free.height - height * zoom };
      // No meio, se der; senão, encostado para longe dos painéis, que ficam em cima à esquerda.
      const spot = [[0.5, 0.5], [0.5, 1], [1, 0.5], [1, 1]].map(([right, down]) => ({
        x: free.x + spare.x * right! - left * zoom, y: free.y + spare.y * down! - top * zoom,
      })).find(({ x, y }) => !panels || all.every((box) => {
        const at = { left: x + box.x * zoom, top: y + box.y * zoom };
        return at.left >= panels.x + panels.width || at.left + box.width * zoom <= panels.x || at.top >= panels.y + panels.height || at.top + box.height * zoom <= panels.y;
      }));
      if (spot) {
        best = { columns, zoom, ...spot };
        break;
      }
    }
  }
  return best;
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

/** A terra de cada projeto, pela ordem em que foram criados: projetos vizinhos não repetem, e um projeto novo não muda a dos outros. */
export function landsOf(projects: readonly Pick<Project, "id" | "created_at">[]): Map<string, number> {
  const oldest = [...projects].sort((a, b) => a.created_at.localeCompare(b.created_at) || a.id.localeCompare(b.id));
  return new Map(oldest.map((project, i) => [project.id, i]));
}
