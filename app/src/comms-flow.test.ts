import { getBezierPath, getSmoothStepPath, Position } from "@xyflow/react";
import { expect, test } from "vitest";
import { alongCurve, crosses, pointsOf } from "@/lib/edge-route";
import type { CommsFlowCard } from "@/lib/comms";
import type { NodeRef, Task, TaskStatus } from "@/api";
import { taskDefaults } from "@/test/fixtures";
import { chartPositions, flowElements } from "./components/CommsFlow";
import { DEFAULT_VIEW, fieldRows, sidePositions } from "@/lib/live-view";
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

/** Duas equipes e quem está solto, com linhas entre elas, uma revisão e `open` com o chat aberto. */
function teams(open: Record<string, { w: number; h: number }>, moved: Record<string, { x: number; y: number }> = {}) {
  const person = (key: string, parent: string | null, depth: number) => ({ ...card(key, parent, depth), node: { kind: "task" as const, id: key } });
  const cards: CommsFlowCard[] = [card("user", null, 0), person("a", "user", 1), ...["a1", "a2", "a3", "a4", "a5", "a6", "a7"].map((key) => person(key, "a", 2)),
    person("b", "user", 1), person("b1", "b", 2), person("b2", "b", 2), person("c", "user", 1)];
  const grow = (key: string) => (open[key] ? { w: open[key].w - 264, h: open[key].h - 176 } : { w: 0, h: 0 });
  const at = new Map([...chartPositions(cards, grow)].map(([key, { x, y }]) => [key, { x: x + (moved[key]?.x ?? 0), y: y + (moved[key]?.y ?? 0) }]));
  const names = { current: { kind: "task", id: "" }, title: () => null, task: (node: { id: string }) => ({ ...taskDefaults, id: node.id, status: "running" }), agent: () => "codex", link: () => null } as unknown as LaneNames;
  const talks = [["a1", "b2"], ["a", "c"], ["b1", "a7"]].map(([from, to]) => ({ from: from!, to: to!, messages: [] }));
  const reviews = [{ reviewer: "b1", task: "b2", approved: true, findings: 0 }] as never;
  const { nodes, edges } = flowElements({ cards, talks, reviews, names, selection: null, onSelect: () => {}, narrow: false, width: 0, at, movable: true, byState: true, grow, mode: "spent", t: ((key: string) => key) as never });
  const boxes = new Map(nodes.map(({ id, position, data }) => [id, { ...position, width: data.width, height: data.height }]));
  const crossing = edges.filter((edge) => {
    const [a, b] = [boxes.get(edge.source)!, boxes.get(edge.target)!];
    const top = edge.targetHandle === "top";
    const path = (edge.data?.route as { path: string } | undefined)?.path ?? getSmoothStepPath({
      sourceX: a.x + a.width / 2, sourceY: a.y + a.height, sourcePosition: Position.Bottom, targetX: b.x + b.width / 2, targetY: top ? b.y : b.y + b.height,
      targetPosition: top ? Position.Top : Position.Bottom, ...(edge as { pathOptions?: object }).pathOptions, borderRadius: 0,
    })[0];
    return crosses(pointsOf(path), boxes.values());
  });
  return { crossing: crossing.map(({ id }) => id), edges, nodes };
}

test("nenhuma linha passa por um chat aberto: entre equipes, na árvore e na revisão, também ao redimensionar e arrastar", () => {
  const big = { w: 360, h: 520 };
  expect(teams({}).crossing).toEqual([]);
  expect(teams({ a: big, a1: big, a5: big, b: big }).crossing).toEqual([]);
  expect(teams({ a2: { w: 900, h: 1500 }, b: { w: 320, h: 320 }, b2: big, c: { w: 700, h: 1600 } }).crossing).toEqual([]);
  expect(teams(Object.fromEntries(["a", "a1", "a2", "a3", "a4", "a5", "a6", "a7", "b", "b1", "b2", "c"].map((key) => [key, big]))).crossing).toEqual([]);
  // Arrastado para longe da equipe, com outro chat no meio do caminho.
  const dragged = teams({ b: big, c: { w: 400, h: 1400 } }, { a4: { x: 3600, y: 200 }, c: { x: 0, y: -100 }, b1: { x: -200, y: 900 } });
  expect(dragged.crossing).toEqual([]);
  expect(dragged.edges.find((edge) => edge.id === "tree:a4")?.type).toBe("talk");
});

test("no canvas as pontas das linhas vêm com o cartão, para elas não sumirem enquanto ele é arrastado", () => {
  const { nodes } = teams({ a: { w: 400, h: 600 } });
  const { measured, handles } = nodes.find(({ id }) => id === "a")!;
  expect(measured).toEqual({ width: 400, height: 600 });
  expect(handles!.find(({ id }) => id === "bottom")).toMatchObject({ x: 200, y: 600 });
});

test("deitado ou com linhas curvas, nenhuma linha passa por um chat aberto", () => {
  const person = (key: string, parent: string, depth: number) => ({ ...card(key, parent, depth), node: { kind: "task" as const, id: key } });
  const cards: CommsFlowCard[] = [card("user", null, 0), person("a", "user", 1), ...["a1", "a2", "a3", "a4", "a5", "a6", "a7"].map((key) => person(key, "a", 2)), person("b", "user", 1)];
  const names = { current: { kind: "task", id: "" }, title: () => null, task: (node: { id: string }) => ({ ...taskDefaults, id: node.id, status: "running" }), agent: () => "codex", link: () => null } as unknown as LaneNames;
  const rows = fieldRows(DEFAULT_VIEW);
  const draw = (links: "down" | "right", curved: boolean, open: string[]) => {
    const grow = (key: string) => (open.includes(key) ? { w: 400, h: 420 } : { w: 0, h: 0 });
    const at = links === "down" ? chartPositions(cards, grow) : sidePositions(cards, ({ key }) => (key === "user" ? 48 : 176 + grow(key).h), 336, undefined, grow);
    const { nodes, edges } = flowElements({
      cards, talks: [{ from: "a1", to: "b", messages: [] }], reviews: [{ reviewer: "a1", task: "a3", approved: true, findings: 0 }] as never, names, selection: null, onSelect: () => {},
      narrow: false, width: 0, at, movable: true, byState: true, grow, look: { rows, messages: true, highlight: "all", links, curved, draggable: true }, mode: "spent", t: ((key: string) => key) as never,
    });
    const boxes = new Map(nodes.map(({ id, position, data }) => [id, { ...position, width: data.width, height: data.height }]));
    const chats = open.map((key) => boxes.get(key)!);
    const end = (key: string, handle: string) => {
      const { x, y, width, height } = boxes.get(key)!;
      return { top: [x + width / 2, y, Position.Top], bottom: [x + width / 2, y + height, Position.Bottom], left: [x, y + height / 2, Position.Left], right: [x + width, y + height / 2, Position.Right] }[handle] as [number, number, Position];
    };
    const crossing = edges.filter((edge) => {
      const route = edge.data?.route as { path: string } | undefined;
      const [[sourceX, sourceY, sourcePosition], [targetX, targetY, targetPosition]] = [end(edge.source, edge.sourceHandle!), end(edge.target, edge.targetHandle!)];
      const ends = { sourceX, sourceY, sourcePosition, targetX, targetY, targetPosition };
      if (!route && edge.type === "default") return crosses(alongCurve(pointsOf(getBezierPath(ends)[0])), chats);
      return crosses(pointsOf(route?.path ?? getSmoothStepPath({ ...ends, ...(edge as { pathOptions?: object }).pathOptions, borderRadius: 0 })[0]), chats);
    });
    return { crossing: crossing.map(({ id }) => id), types: edges.filter(({ id }) => id.startsWith("tree:")).map(({ type }) => type) };
  };
  for (const links of ["down", "right"] as const) for (const curved of [false, true]) {
    for (const open of [[], ["a2"], ["a1", "a2"], ["a", "a2", "a5", "b"]]) expect(draw(links, curved, open).crossing, `${links} ${curved} ${open.join("+")}`).toEqual([]);
  }
  // Sem chat aberto, a linha curva continua curva.
  expect(new Set(draw("down", true, []).types)).toEqual(new Set(["default"]));
});
