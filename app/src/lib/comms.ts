import { useQueries, useQuery, type QueryClient } from "@tanstack/react-query";
import { api, type AgentKind, type AgentMessage, type CommsTree, type CommsView, type MessageStatus, type NodeRef, type Task } from "@/api";
import { hueColor, nameHash } from "@/lib/project-color";

/** Prefixo das consultas de comunicação; quem muda tarefas ou reindexa sessões invalida por ele. */
export const COMMS_KEY = "comms";

// As sessões mudam por fora do daemon (o indexador relê os arquivos de tempos em tempos), então
// as consultas de sessão vencem sozinhas; as de tarefa também são invalidadas quando a árvore muda.
const SESSION_STALE = 30_000;
const SESSION_REFRESH = 60_000;

export const nodeKey = (node: NodeRef) =>
  node.kind === "task" ? `task:${node.id}` : `session:${node.agent}:${node.id}`;

export const sameNode = (a: NodeRef | null | undefined, b: NodeRef | null | undefined) =>
  !!a && !!b && nodeKey(a) === nodeKey(b);

export function useCommsView(node: NodeRef) {
  return useQuery({
    queryKey: [COMMS_KEY, "view", nodeKey(node)],
    queryFn: () => (node.kind === "task" ? api.taskComms(node.id) : api.sessionComms(node.agent, node.id)),
    staleTime: node.kind === "session" ? SESSION_STALE : Infinity,
    refetchInterval: node.kind === "session" ? SESSION_REFRESH : false,
    retry: false,
  });
}

const treeQuery = (node: NodeRef) => ({
  queryKey: [COMMS_KEY, "tree", nodeKey(node)],
  queryFn: () => api.commsTree(node),
  staleTime: node.kind === "session" ? SESSION_STALE : Infinity,
  refetchInterval: node.kind === "session" ? SESSION_REFRESH : (false as const),
  retry: false,
});

/** Algo mudou nestas tarefas: refaz a comunicação delas. A árvore inteira, já lida, em que nenhuma está continua valendo. */
export const refreshComms = (qc: QueryClient, ids: readonly (string | null | undefined)[]) => qc.invalidateQueries({
  queryKey: [COMMS_KEY],
  predicate: ({ queryKey, state }) => {
    if (!String(queryKey[2]).startsWith("task:")) return false;
    const tree = queryKey[1] === "tree" ? state.data as CommsTree | undefined : undefined;
    return !tree || tree.truncated || tree.nodes.some(({ node }) => ids.includes(node.id));
  },
});

export function useCommsTree(node: NodeRef, enabled = true) {
  return useQuery({ ...treeQuery(node), enabled });
}

/** Fora do hook e num objeto comum: assim o resultado mantém a identidade enquanto nada muda. */
const treesByRoot = (results: { data?: CommsTree }[]): Readonly<Record<string, CommsTree>> =>
  Object.fromEntries(results.flatMap(({ data }) => (data ? [[data.root.id, data]] : [])));

/** As mensagens de várias equipes, pelo id de quem começou cada uma. É a mesma consulta da aba Comunicação. */
export const useCommsTrees = (roots: readonly string[]) =>
  useQueries({ queries: roots.map((id) => treeQuery({ kind: "task", id })), combine: treesByRoot });

export function useCommsPending(days: number) {
  return useQuery({
    queryKey: [COMMS_KEY, "pending", days],
    queryFn: () => api.commsPending(days),
    staleTime: SESSION_STALE,
    refetchInterval: SESSION_REFRESH,
    retry: false,
  });
}

/** Horário que ordena a mensagem: o envio, ou a chegada quando só o destinatário foi visto. */
export const messageTime = (m: AgentMessage) => m.sent_at ?? m.delivered_at ?? m.read_at;

/** A última mensagem que alguém mandou, ou `null` se ninguém mandou nenhuma. */
export const lastSent = (messages: readonly AgentMessage[]): AgentMessage | null =>
  messages.reduce<AgentMessage | null>((last, message) => message.sent_at && (!last || Date.parse(message.sent_at) >= Date.parse(last.sent_at!)) ? message : last, null);

/** Pela data, não pelo texto: `…T10:00:00Z` (sem fração) vem depois de `…T10:00:00.700Z` na comparação de texto. */
export function sortMessages(list: AgentMessage[]): AgentMessage[] {
  const at = (m: AgentMessage) => {
    const time = messageTime(m);
    return time ? Date.parse(time) : -Infinity;
  };
  return [...list].sort((a, b) => at(a) - at(b) || a.id.localeCompare(b.id));
}

export type Direction = "sent" | "received" | "other";

/** Enviada ou recebida do ponto de vista de `node`; `other` entre dois outros nós da árvore. */
export function direction(m: AgentMessage, node: NodeRef): Direction {
  if (sameNode(m.from, node)) return "sent";
  if (sameNode(m.to, node)) return "received";
  return "other";
}

export type Stage = { stage: Exclude<MessageStatus, "failed">; at: string | null; reached: boolean };

const RANK: Record<MessageStatus, number> = { failed: 0, sent: 1, delivered: 2, read: 3 };

/** Etapas enviada → entregue → lida, com o horário de cada uma (quando a CLI gravou). */
export function stages(m: AgentMessage): Stage[] {
  const rank = RANK[m.status];
  return [
    { stage: "sent", at: m.sent_at, reached: rank >= 1 },
    { stage: "delivered", at: m.delivered_at, reached: rank >= 2 },
    { stage: "read", at: m.read_at, reached: rank >= 3 },
  ];
}

/** Por que uma mensagem precisa de atenção: falhou, não chegou, ou chegou e ninguém leu. */
export type PendingReason = "failed" | "undelivered" | "unread";

export function pendingReason(m: AgentMessage): PendingReason | null {
  if (m.status === "failed") return "failed";
  if (m.status === "sent") return "undelivered";
  if (m.status === "delivered" && !m.read_at) return "unread";
  return null;
}

/** A tarefa em que cada sessão da árvore nasceu: os subagentes que a CLI dela abriu, de qualquer nível. */
export function subagentOwners(tree: CommsTree | undefined): Map<string, string> {
  const owners = new Map<string, string>();
  // Em largura: o pai vem sempre antes.
  for (const { node, parent } of tree?.nodes ?? []) {
    if (node.kind !== "session" || !parent) continue;
    const owner = parent.kind === "task" ? parent.id : owners.get(nodeKey(parent));
    if (owner) owners.set(nodeKey(node), owner);
  }
  return owners;
}

/** Nó da árvore montada a partir da lista em largura de `GET /comms/tree`. */
export interface CommsTreeItem {
  node: NodeRef;
  key: string;
  label: string | null;
  /** Mensagens enviadas ou recebidas por este nó dentro da árvore. */
  messages: number;
  children: CommsTreeItem[];
}

/**
 * Monta a árvore aninhada. Nós cujo pai não veio na lista (árvore cortada) ficam na raiz, para
 * não sumirem; a raiz é o `root` da resposta, ou o primeiro nó.
 */
export function buildCommsTree(tree: CommsTree): CommsTreeItem | null {
  if (tree.nodes.length === 0) return null;
  const counts = new Map<string, number>();
  for (const m of tree.messages) {
    const ends = new Set([m.from, m.to].filter((n): n is NodeRef => !!n).map(nodeKey));
    for (const key of ends) counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  const items = new Map<string, CommsTreeItem>();
  for (const n of tree.nodes) {
    const key = nodeKey(n.node);
    if (!items.has(key)) items.set(key, { node: n.node, key, label: n.label, messages: counts.get(key) ?? 0, children: [] });
  }
  const rootKey = items.has(nodeKey(tree.root)) ? nodeKey(tree.root) : nodeKey(tree.nodes[0].node);
  const root = items.get(rootKey)!;
  const placed = new Set([rootKey]);
  for (const n of tree.nodes) {
    const key = nodeKey(n.node);
    if (placed.has(key)) continue;
    placed.add(key);
    const parent = (n.parent && items.get(nodeKey(n.parent))) || root;
    parent.children.push(items.get(key)!);
  }
  return root;
}

export function treeBranches(item: CommsTreeItem): string[] {
  if (item.children.length === 0) return [];
  return [item.key, ...item.children.flatMap(treeBranches)];
}

export function treeSize(item: CommsTreeItem): number {
  return 1 + item.children.reduce((sum, child) => sum + treeSize(child), 0);
}

/** Agent de um nó: o da sessão, ou o da tarefa quando ela está entre as conhecidas. */
export function nodeAgent(node: NodeRef, taskAgents?: ReadonlyMap<string, AgentKind>): AgentKind | null {
  return node.kind === "session" ? node.agent : (taskAgents?.get(node.id) ?? null);
}

/** A raia do usuário: ele não é um nó, e a mensagem diz pela marca que uma das pontas é ele. */
export const USER_KEY = "user";

export const senderKey = (m: AgentMessage) => (m.tag === "user" ? USER_KEY : participantKey(m.from, m.from_name));
export const receiverKey = (m: AgentMessage) => (m.tag === "reply" ? USER_KEY : participantKey(m.to, m.to_name));

/** Quem fala numa mensagem: o nó, quando conhecido, ou só o nome que a CLI gravou. */
export const participantKey = (node: NodeRef | null, name: string | null) =>
  node ? nodeKey(node) : `name:${name ?? ""}`;

/**
 * Nome curto de cada participante no fio, tirado do que as próprias mensagens dizem (o `from_name` de
 * quem enviou, o `to_name` com que o remetente chamou o destino, como `delta` ou `team-lead`).
 */
export function participantNames(messages: AgentMessage[]): Map<string, string> {
  const names = new Map<string, string>();
  for (const m of messages) {
    if (m.from && m.from_name && !names.has(nodeKey(m.from))) names.set(nodeKey(m.from), m.from_name);
    if (m.to && m.to_name && !names.has(nodeKey(m.to))) names.set(nodeKey(m.to), m.to_name);
  }
  return names;
}

/**
 * Cor de um participante no chat em grupo. Provisória: um tom tirado do hash da chave (sempre o mesmo
 * para o mesmo participante), espalhado pela roda de cores. Usada via `--chat` com `color-mix`, para
 * acompanhar o tema claro ou escuro.
 */
export function participantColor(key: string): string {
  return hueColor(Math.round((nameHash(key) * 137.508) % 360));
}

/** Iniciais para o avatar: duas letras ou dígitos do nome (`team-lead` → `TL`, `delta` → `DE`). */
export function initials(name: string): string {
  const words = name.split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  const text = words.length > 1 ? words[0][0] + words[1][0] : (words[0] ?? "?").slice(0, 2);
  return text.toUpperCase();
}

/** Intervalo em que mensagens seguidas do mesmo remetente para o mesmo destino ficam juntas. */
const GROUP_MS = 5 * 60_000;

/** Continua a mensagem anterior (mesmo remetente e destino, pouco depois): o chat esconde o cabeçalho. */
export function continuesPrevious(prev: AgentMessage | undefined, m: AgentMessage): boolean {
  if (!prev) return false;
  if (senderKey(prev) !== senderKey(m) || receiverKey(prev) !== receiverKey(m)) return false;
  const a = messageTime(prev);
  const b = messageTime(m);
  return !!a && !!b && Date.parse(b) - Date.parse(a) <= GROUP_MS;
}

/**
 * Nó de cada nome que as mensagens usam para um agent: os filhos pelo tipo (`delta`, o `name` de um
 * teammate) e pelo id da sessão, o pai como `team-lead`/`coordinator`, e o que as próprias mensagens
 * ligam a um nó. Serve para a aba Conversa virar link nos nomes.
 */
export function agentLinks(view: CommsView | undefined): (name: string) => NodeRef | null {
  const map = new Map<string, NodeRef>();
  if (view) {
    for (const link of view.children) {
      if (!link.child) continue;
      map.set(link.child.id, link.child);
      if (link.agent_type && !map.has(link.agent_type)) map.set(link.agent_type, link.child);
    }
    const parent = view.parents[0]?.parent;
    if (parent) {
      map.set("team-lead", parent);
      map.set("coordinator", parent);
    }
    for (const m of view.messages) {
      if (m.from && m.from_name && !map.has(m.from_name)) map.set(m.from_name, m.from);
      if (m.to && m.to_name && !map.has(m.to_name)) map.set(m.to_name, m.to);
    }
  }
  return (name) => map.get(name) ?? null;
}

/** Uma raia do diagrama: quem fala ou recebe, na ordem em que aparece. */
export interface CommsLane {
  key: string;
  node: NodeRef | null;
  name: string | null;
}

/** Uma mensagem no diagrama, da raia `from` à raia `to` (posições em `lanes`). */
export interface CommsLaneRow {
  message: AgentMessage;
  from: number;
  to: number;
  /** Tempo parado desde a mensagem anterior, quando passa de `LANE_GAP_MS`. */
  gap: number | null;
}

/** Silêncio a partir do qual o diagrama marca o intervalo entre duas mensagens. */
const LANE_GAP_MS = 60_000;

/** As raias e as setas do diagrama de sequência, a partir das mensagens já em ordem de horário. */
export function commsLanes(messages: AgentMessage[], order?: ReadonlyMap<string, number>): { lanes: CommsLane[]; rows: CommsLaneRow[] } {
  let lanes: CommsLane[] = [];
  const short = participantNames(messages);
  const index = new Map<string, number>();
  const lane = (key: string, node: NodeRef | null, name: string | null) => {
    const known = index.get(key);
    if (known !== undefined) return known;
    index.set(key, lanes.length);
    return lanes.push({ key, node, name: (node && short.get(key)) || name }) - 1;
  };
  let last: number | null = null;
  const rows = messages.map((message) => {
    const time = messageTime(message);
    const at = time ? Date.parse(time) : null;
    const gap = at !== null && last !== null && at - last >= LANE_GAP_MS ? at - last : null;
    if (at !== null) last = at;
    return { message, from: lane(senderKey(message), message.from, message.from_name), to: lane(receiverKey(message), message.to, message.to_name), gap };
  });
  if (!order?.size) return { lanes, rows };
  // O usuário primeiro; quem a árvore não conhece, no fim, na ordem em que apareceu.
  const rank = (lane: CommsLane) => (lane.key === USER_KEY ? -1 : (order.get(lane.key) ?? order.size));
  const sorted = [...lanes].sort((a, b) => rank(a) - rank(b));
  const place = lanes.map((lane) => sorted.indexOf(lane));
  lanes = sorted;
  return { lanes, rows: rows.map((row) => ({ ...row, from: place[row.from], to: place[row.to] })) };
}

/** A primeira linha de uma mensagem para caber na seta: sem as marcas do Markdown e com os hashes encurtados. */
export function messageLine(body: string): string {
  const line = body.split("\n").find((l) => l.trim()) ?? "";
  return line
    .replace(/^\s*(?:#{1,6}|\*)\s+/, "")
    .replace(/`+|\*{2,}/g, "")
    .replace(/\*(\S(?:[^*]*\S)?)\*/g, "$1")
    .replace(/\b[0-9a-f]{24,}\b/gi, (hash) => `${hash.slice(0, 6)}…`).trim();
}

/** Uma equipe do diagrama: quem delegou (`lead`) e todos os que descendem dele. */
export interface CommsTeam {
  lead: string;
  members: string[];
}

/**
 * A ordem das raias pela árvore (cada um seguido dos seus) e as equipes: os filhos da raiz que também delegaram. Os
 * filhos diretos da raiz sem ninguém embaixo não formam equipe.
 */
export function commsTeams(root: CommsTreeItem | null): { order: Map<string, number>; teams: CommsTeam[] } {
  const keys = (item: CommsTreeItem): string[] => [item.key, ...item.children.flatMap(keys)];
  const order = new Map((root ? keys(root) : []).map((key, i) => [key, i]));
  const teams = (root?.children ?? [])
    .filter((child) => child.children.length > 0)
    .map((child) => ({ lead: child.key, members: child.children.flatMap(keys) }));
  return { order, teams };
}

/** Um agent no fluxo: o último pedido que recebeu de cima e o que respondeu depois dele. */
export interface CommsFlowCard {
  key: string;
  node: NodeRef | null;
  name: string | null;
  parent: string | null;
  depth: number;
  /** Mensagens que ele mandou ou recebeu. */
  count: number;
  /** Quantas instruções recebeu de quem o chamou: mais de uma, o trabalho voltou ou continuou. */
  rounds: number;
  ask: AgentMessage | null;
  answer: AgentMessage | null;
  /** A conversa de quem escreveu de outra equipe, ou para outra: aqui só há as mensagens trocadas com ela. */
  outside?: true;
  /** Um cartão que só resume outros (os terminados de uma equipe): o texto dele. */
  note?: string;
  /** As tarefas que esse resumo esconde: ainda contam no custo da equipe. */
  folded?: Task[];
  /** Uma sessão do terminal, que não é tarefa: a última coisa que fez. */
  live?: { text: string; at: string; active: boolean; source: string };
}

/** Conversa entre dois agents que não são pai e filho: irmãos, ou o usuário falando direto com uma subtarefa. */
export interface CommsFlowTalk {
  from: string;
  to: string;
  messages: AgentMessage[];
}

/**
 * O fluxo da árvore: um cartão por agent, cada um depois de quem o chamou e antes dos seus, os irmãos na ordem em que
 * entraram na conversa; e as conversas de lado, juntas por par. `messages` vem em ordem de horário.
 */
export function commsFlow(root: CommsTreeItem | null, messages: AgentMessage[]): { cards: CommsFlowCard[]; talks: CommsFlowTalk[] } {
  const { lanes } = commsLanes(messages);
  const first = new Map(lanes.map((lane, i) => [lane.key, i]));
  const parents = new Map<string, string | null>();
  const nodes = new Map<string, NodeRef | null>(lanes.map((lane) => [lane.key, lane.node]));
  const visit = (item: CommsTreeItem, parent: string | null) => {
    parents.set(item.key, parent);
    nodes.set(item.key, item.node);
    item.children.forEach((child) => visit(child, item.key));
  };
  const outside = new Set<string>();
  if (first.has(USER_KEY)) parents.set(USER_KEY, null);
  if (root) visit(root, first.has(USER_KEY) ? USER_KEY : null);
  // Quem a árvore não conhece fica embaixo de quem primeiro falou com ele. A conversa do assistente ou do bot que escreveu
  // de fora, ou a que ele escreveu fora daqui, não delegou a ninguém desta árvore: fica no topo, ligada pela linha tracejada.
  for (const m of messages) {
    const [a, b] = [senderKey(m), receiverKey(m)];
    if (m.author) for (const key of [a, b]) if (!parents.has(key)) {
      parents.set(key, null);
      outside.add(key);
    }
    if (!parents.has(a)) parents.set(a, parents.has(b) && b !== a ? b : null);
    if (!parents.has(b)) parents.set(b, b !== a ? a : null);
  }

  const children = new Map<string | null, string[]>();
  for (const [key, parent] of parents) children.set(parent, [...(children.get(parent) ?? []), key]);
  const cards: CommsFlowCard[] = [];
  const place = (key: string, depth: number) => {
    const parent = parents.get(key) ?? null;
    const own = messages.filter((m) => senderKey(m) === key || receiverKey(m) === key);
    const ask = own.findLast((m) => receiverKey(m) === key && (m.tag === "instruction" || m.tag === "user" || (!m.tag && senderKey(m) === parent))) ?? null;
    const answer = own.slice(ask ? own.indexOf(ask) + 1 : 0)
      .findLast((m) => senderKey(m) === key && (m.handback || m.tag === "reply" || m.tag === "question")) ?? null;
    cards.push({ key, node: nodes.get(key) ?? null, name: lanes.find((lane) => lane.key === key)?.name ?? null, parent, depth, count: own.length, rounds: own.filter((m) => m.tag === "instruction" && receiverKey(m) === key && (!m.author || senderKey(m) === parent)).length, ask, answer, ...(outside.has(key) && { outside: true as const }) });
    const rank = (child: string) => first.get(child) ?? Infinity;
    [...(children.get(key) ?? [])].sort((a, b) => (rank(a) === rank(b) ? 0 : rank(a) - rank(b))).forEach((child) => place(child, depth + 1));
  };
  (children.get(null) ?? []).forEach((key) => place(key, 0));

  return { cards, talks: sideTalks(messages, parents) };
}

/** As conversas entre dois agents de `parents` que não são pai e filho, juntas por par. `messages` vem em ordem de horário. */
export function sideTalks(messages: readonly AgentMessage[], parents: ReadonlyMap<string, string | null>): CommsFlowTalk[] {
  const talks = new Map<string, CommsFlowTalk>();
  for (const m of messages) {
    const [from, to] = [senderKey(m), receiverKey(m)];
    if (from === to || !parents.has(from) || !parents.has(to) || parents.get(from) === to || parents.get(to) === from) continue;
    const id = [from, to].sort().join("|");
    const talk = talks.get(id);
    if (talk) talk.messages.push(m);
    else talks.set(id, { from, to, messages: [m] });
  }
  return [...talks.values()];
}

/** As mensagens entre `a` e `b` ou, sem `b`, todas as de `a`. */
export const messagesOf = (messages: AgentMessage[], a: string, b?: string | null) => messages.filter((m) => {
  const ends = [senderKey(m), receiverKey(m)];
  return ends.includes(a) && (!b || ends.includes(b));
});

/** Só as mensagens dos agents escolhidos: com um, todas as dele; com mais, as trocadas entre eles; sem nenhum, todas. */
export function filterByAgents(messages: AgentMessage[], picked: ReadonlySet<string>): AgentMessage[] {
  if (picked.size === 0) return messages;
  const has = (key: string) => picked.has(key);
  return messages.filter((m) => (picked.size === 1 ? has(senderKey(m)) || has(receiverKey(m)) : has(senderKey(m)) && has(receiverKey(m))));
}
