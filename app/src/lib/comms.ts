import { useQuery } from "@tanstack/react-query";
import { api, type AgentKind, type AgentMessage, type CommsTree, type CommsView, type MessageStatus, type NodeRef } from "@/api";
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

export function useCommsTree(node: NodeRef, enabled = true) {
  return useQuery({
    queryKey: [COMMS_KEY, "tree", nodeKey(node)],
    queryFn: () => api.commsTree(node),
    staleTime: node.kind === "session" ? SESSION_STALE : Infinity,
    refetchInterval: node.kind === "session" ? SESSION_REFRESH : false,
    enabled,
    retry: false,
  });
}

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
  if (participantKey(prev.from, prev.from_name) !== participantKey(m.from, m.from_name)) return false;
  if (participantKey(prev.to, prev.to_name) !== participantKey(m.to, m.to_name)) return false;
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
