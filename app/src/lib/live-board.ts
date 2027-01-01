import { isSettled, type ActiveSession, type AgentKind, type CliSubagent, type CommsTree, type Task } from "@/api";
import type { CommsReview } from "@/bindings/core";
import { buildCommsTree, commsFlow, nodeKey, sideTalks, sortMessages, USER_KEY, type CommsFlowCard, type CommsFlowTalk } from "@/lib/comms";
import { byStart } from "@/lib/live";
import { taskName } from "@/lib/task-name";
import { openQuestions } from "@/lib/asked-question";
import { sameSize, type Grow } from "@/lib/live-chats";
import { attentionSections, type AttentionSections } from "@/lib/attention";

/** Uma equipe em andamento: quem começou e, embaixo, o que foi delegado, com a profundidade de cada um. */
export interface LiveTeam {
  root: Task;
  members: { task: Task; depth: number }[];
}

/** Uma pergunta de um turno que já acabou só fica no Ao vivo por este tempo; depois, segue na caixa do cabeçalho. */
const ANSWER_MS = 24 * 60 * 60_000;
/** Por quanto tempo o que terminou aparece. */
const FINISHED_MS = 60 * 60_000;

const settledAt = (task: Task) => (task.finished_at ? Date.parse(task.finished_at) : 0);

/** Trabalha ou vai trabalhar sem ajuda. O bloqueado espera o usuário, e aparece só no que precisa dele. */
const moving = (task: Task) => !isSettled(task.status) && task.status !== "blocked";

/** As equipes com alguém trabalhando ou na fila. Quem já terminou fica se terminou depois que a raiz começou. */
export function liveTeams(tasks: readonly Task[]): LiveTeam[] {
  const byId = new Map(tasks.map((task) => [task.id, task]));
  const children = new Map<string, Task[]>();
  const roots: Task[] = [];
  for (const task of tasks) {
    if (task.parent_id && byId.has(task.parent_id)) children.set(task.parent_id, [...(children.get(task.parent_id) ?? []), task]);
    else roots.push(task);
  }
  const byCreated = (a: Task, b: Task) => a.created_at.localeCompare(b.created_at);
  const under = (task: Task, depth: number): LiveTeam["members"] =>
    (children.get(task.id) ?? []).sort(byCreated).flatMap((child) => [{ task: child, depth }, ...under(child, depth + 1)]);
  return roots.flatMap((root) => {
    const all = under(root, 1);
    if (![root, ...all.map(({ task }) => task)].some(moving)) return [];
    const since = root.started_at ? Date.parse(root.started_at) : 0;
    return [{ root, members: all.filter(({ task }) => !isSettled(task.status) || settledAt(task) >= since) }];
  }).sort((a, b) => byCreated(a.root, b.root));
}

/** O que espera o usuário agora. A pergunta com que uma subtarefa terminou é de quem a delegou, e não dele. */
export function liveAnswers(tasks: readonly Task[], now: number): AttentionSections["answer"] {
  return attentionSections(tasks).answer.filter(({ task, kind }) =>
    !(kind === "question" && task.parent_id && openQuestions(task).length === 0)
    && (!isSettled(task.status) || now - settledAt(task) < ANSWER_MS));
}

/** As tarefas e conversas do usuário que acabaram há pouco e não esperam resposta, da mais nova à mais velha. */
export function justFinished(tasks: readonly Task[], now: number, busy: ReadonlySet<string>): Task[] {
  return tasks
    .filter((task) => !task.parent_id && isSettled(task.status) && !busy.has(task.id) && now - settledAt(task) < FINISHED_MS)
    .sort((a, b) => settledAt(b) - settledAt(a));
}

/** Até este número, os terminados de uma equipe ficam à vista. */
const DONE_ROWS = 3;
/** A chave do cartão que junta os terminados de uma equipe, seguida do id da raiz. */
export const DONE_KEY = "done:";

/** Separa os terminados quando são muitos: eles dizem pouco enquanto os outros trabalham. Quem ainda tem alguém ativo embaixo fica. */
export function foldDone(members: LiveTeam["members"], open: boolean): { members: LiveTeam["members"]; done: Task[] } {
  const busy = new Set<string | null>();
  // Cada um vem depois de quem o chamou: de trás para frente, quem está ativo segura todos os de cima.
  for (const { task } of [...members].reverse()) if (!isSettled(task.status) || busy.has(task.id)) busy.add(task.parent_id);
  const rest = members.filter(({ task }) => isSettled(task.status) && !busy.has(task.id));
  if (open || rest.length <= DONE_ROWS) return { members, done: [] };
  return { members: members.filter((member) => !rest.includes(member)), done: rest.map(({ task }) => task) };
}

/**
 * As conversas de lado entre os cartões à vista, de equipes iguais ou diferentes. A mensagem entre duas árvores está nas
 * duas com o mesmo id, e conta uma vez.
 */
export function liveTalks(cards: readonly Pick<CommsFlowCard, "key" | "parent">[], trees: Iterable<CommsTree>): CommsFlowTalk[] {
  const messages = new Map([...trees].flatMap((tree) => tree.messages.map((message) => [message.id, message])));
  // Quem está solto na tela (o que terminou agora) também é do usuário: a conversa dos dois não é de lado.
  return sideTalks(sortMessages([...messages.values()]), new Map(cards.map(({ key, parent }) => [key, key === USER_KEY ? null : parent ?? USER_KEY])));
}

/**
 * Todas as equipes num fluxo só, com o usuário no topo. `trees` traz a comunicação de cada raiz, de onde saem os pedidos,
 * as conversas de lado e as revisões; enquanto ela não chega, os cartões já aparecem com o que a tarefa diz. Os terminados
 * de uma equipe viram um cartão só, a não ser nas de `folds.open`. `others` são os outros cartões da tela, para as conversas com eles.
 */
export function liveFlow(teams: readonly LiveTeam[], trees: ReadonlyMap<string, CommsTree>, folds: { open: ReadonlySet<string>; label: (done: number, failed: number) => string }, others: readonly CommsFlowCard[] = []): ReturnType<typeof commsFlow> & { reviews: CommsReview[] } {
  const key = (task: Pick<Task, "id">) => nodeKey({ kind: "task", id: task.id });
  const user: CommsFlowCard = { key: USER_KEY, node: null, name: null, parent: null, depth: 0, count: 0, rounds: 0, ask: null, answer: null };
  const cards = [user];
  const blank = { ...user };
  const reviews: CommsReview[] = [];
  for (const { root, members: all } of teams) {
    const { members, done } = foldDone(all, folds.open.has(root.id));
    const tree = trees.get(root.id);
    const flow = tree ? commsFlow(buildCommsTree(tree), sortMessages(tree.messages)) : null;
    const known = new Map(flow?.cards.map((card) => [card.key, card]));
    const here = new Set([USER_KEY, key(root), ...members.map(({ task }) => key(task))]);
    const place = (task: Task, depth: number, parent: string) => cards.push({
      ...blank, ...known.get(key(task)), key: key(task), node: { kind: "task", id: task.id }, name: taskName(task), parent, depth,
    });
    place(root, 1, USER_KEY);
    // O pai que terminou num turno antigo não está aqui: o filho fica embaixo da raiz.
    for (const { task, depth } of members) {
      const parent = task.parent_id && here.has(key({ id: task.parent_id })) ? key({ id: task.parent_id }) : key(root);
      place(task, parent === key(root) ? 2 : depth + 1, parent);
    }
    if (done.length > 0) {
      const failed = done.filter((task) => task.status === "failed").length;
      cards.push({ ...blank, key: `${DONE_KEY}${root.id}`, name: root.id, parent: key(root), depth: 2, note: folds.label(done.length - failed, failed), folded: done });
    }
    user.count += known.get(USER_KEY)?.count ?? 0;
    reviews.push(...(tree?.reviews ?? []));
  }
  return { cards, talks: liveTalks([...cards, ...others], trees.values()), reviews };
}

type Spot = { x: number; y: number };

/** As posições do canvas: as equipes como no organograma e, embaixo de tudo, a fileira do que terminou agora. `grow`: os cartões com o mini chat aberto. */
export function canvasPositions(main: ReadonlyMap<string, Spot>, zone: readonly Pick<CommsFlowCard, "key">[], column: number, row: number, grow: Grow = sameSize): { at: Map<string, Spot>; label: Spot } {
  const spots = [...main.values()];
  const x = Math.min(0, ...spots.map((spot) => spot.x));
  const y = Math.max(0, ...[...main].map(([key, spot]) => spot.y + grow(key).h)) + row + 40;
  const at = new Map(main);
  let next = x;
  for (const card of zone) {
    at.set(card.key, { x: next, y });
    next += column + grow(card.key).w;
  }
  return { at, label: { x, y: y - 32 } };
}

/** Um subagente que a própria CLI abriu, dentro de uma tarefa ou de uma sessão do terminal. Não é tarefa: não tem log nem estado próprios. */
export interface LiveHelper {
  key: string;
  id: string;
  agent: AgentKind;
  /** A chave do cartão de quem o abriu. */
  parent: string;
  title: string | null;
  text: string | null;
  at: string;
  active: boolean;
  /** A tarefa em que ele roda; ausente no de uma sessão do terminal. */
  task?: Task;
}

/** Um subagente que terminou segue à vista por este tempo. */
const HELPER_MS = 5 * 60_000;

export const taskHelpers = (task: Task, list: readonly CliSubagent[], now: number): LiveHelper[] => list
  .filter((sub) => sub.state === "running" || now - Date.parse(sub.last_event_at) < HELPER_MS)
  .map((sub) => ({
    key: `helper:${sub.id}`, id: sub.id, agent: task.agent, parent: nodeKey({ kind: "task", id: task.id }), title: sub.title ?? sub.name ?? sub.agent_type,
    text: sub.last?.text ?? null, at: sub.last_event_at, active: sub.state === "running", task,
  }));

/** Os de uma sessão do terminal já vêm só com os mexidos há pouco; ativo é o que gravou no último minuto. */
export const sessionHelpers = (session: ActiveSession, now: number): LiveHelper[] => [...(session.children ?? [])].sort(byStart).map((child) => ({
  key: `helper:${child.id}`, id: child.id, agent: session.agent, parent: nodeKey({ kind: "session", agent: session.agent, id: session.id }), title: child.title,
  text: child.recent?.at(-1)?.text ?? null, at: child.last_event_at, active: now - Date.parse(child.last_event_at) < 60_000,
}));
