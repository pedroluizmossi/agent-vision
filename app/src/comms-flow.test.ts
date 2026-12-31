import { expect, test } from "vitest";
import type { CommsFlowCard } from "@/lib/comms";
import type { NodeRef, Task, TaskStatus } from "@/api";
import { taskDefaults } from "@/test/fixtures";
import { chartPositions, flowElements } from "./components/CommsFlow";
import { laneColor, type LaneNames } from "./components/CommsLanes";

const card = (key: string, parent: string | null, depth: number): CommsFlowCard =>
  ({ key, parent, depth, node: null, name: key, count: 0, rounds: 0, ask: null, answer: null });

test("muitos filhos dobram em duas fileiras, e poucos ficam numa só", () => {
  const family = (n: number) => [card("pai", null, 0), ...Array.from({ length: n }, (_, i) => card(`f${i}`, "pai", 1))];
  const rows = (n: number) => {
    const at = chartPositions(family(n));
    return new Set([...at].filter(([key]) => key !== "pai").map(([, { y }]) => y)).size;
  };
  expect([rows(5), rows(12)]).toEqual([1, 2]);
  const spots = [...chartPositions(family(12)).values()].map(({ x, y }) => `${x}:${y}`);
  expect(new Set(spots).size).toBe(13);
});

const STATUSES: TaskStatus[] = ["queued", "running", "waiting", "blocked", "review", "completed", "failed", "cancelled"];

/** Um cartão por estado, o usuário, o resumo dos terminados, uma sessão ativa e uma parada, com uma conversa de lado. */
function elements(byState?: boolean) {
  const live = (active: boolean) => ({ text: "lendo", at: "2026-11-24T00:00:00Z", active, source: "Sessão local" });
  const cards: CommsFlowCard[] = [
    card("user", null, 0),
    ...STATUSES.map((status) => ({ ...card(status, "user", 1), node: { kind: "task" as const, id: status } })),
    { ...card("resumo", "user", 1), note: "4 concluídas" },
    { ...card("ativa", "user", 1), live: live(true) },
    { ...card("parada", "user", 1), live: live(false) },
  ];
  const names = {
    current: { kind: "task", id: "" }, title: () => null, agent: () => null, link: () => null,
    task: (node: NodeRef) => node.kind === "task" ? { ...taskDefaults, id: node.id, status: node.id, prompt: "" } as unknown as Task : null,
  } as unknown as LaneNames;
  const { nodes, edges } = flowElements({
    cards, talks: [{ from: "running", to: "queued", messages: [] }], reviews: [], names, selection: null, onSelect: () => {},
    narrow: false, width: 0, at: chartPositions(cards), movable: !!byState, byState, mode: "spent", t: ((key: string) => key) as never,
  });
  return {
    cards, label: edges.find((edge) => edge.id.startsWith("talk:"))!.ariaLabel, talk: edges.find((edge) => edge.id.startsWith("talk:"))!.style!.stroke,
    tone: Object.fromEntries(nodes.map(({ id, data }) => [id, (data.tone as Record<string, string>)["--chat"]])),
    calm: nodes.filter(({ data }) => data.calm).map(({ id }) => id),
  };
}

test("no Ao vivo a cor do cartão é a do estado, e quem não tem estado fica neutro", () => {
  const { tone, calm, talk, label } = elements(true);
  // Sem isto, o React Flow leria os ids das duas pontas.
  expect(label).toBe("running → queued: comms.treeMessages");
  for (const status of STATUSES) expect(tone[status]).toBe(`var(--color-${status})`);
  expect(tone.ativa).toBe(tone.running);
  for (const key of ["user", "resumo", "parada"]) expect(tone[key]).toBe("var(--color-muted-fg)");
  // Quem terminou e quem não tem estado chamam menos atenção.
  expect(calm).toEqual(["user", "review", "completed", "failed", "cancelled", "resumo", "parada"]);
  expect(talk).toContain("var(--color-line)");
});

test("no Fluxo da Comunicação a cor continua sendo a do participante", () => {
  const { cards, tone, calm, talk } = elements();
  for (const one of cards) expect(tone[one.key]).toBe((laneColor(one) as Record<string, string>)["--chat"]);
  expect(calm).toEqual([]);
  expect(talk).toBe(tone.running);
});
