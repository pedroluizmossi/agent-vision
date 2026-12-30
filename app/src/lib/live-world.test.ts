import { expect, test } from "vitest";
import type { ActiveSession, Task, AgentMessage, CommsTree } from "@/api";
import type { LiveHelper } from "@/lib/live-board";
import { beamPath, bestView, landsOf, liveWorld, worldLayout, type Box, partyEnd, PARTY_MS } from "@/lib/live-world";
import { activeSessionDefaults, taskDefaults } from "@/test/fixtures";

const task = (id: string, patch: Partial<Task> = {}) => ({ ...taskDefaults, id, agent: "claude_code", prompt: id, status: "running", ...patch }) as Task;
const helper = (parent: string, active = true) => ({ key: `helper:${parent}`, id: "h", agent: "claude_code", parent, title: null, text: null, at: "", active }) as LiveHelper;
const world = (patch: Partial<Parameters<typeof liveWorld>[0]>) => liveWorld({ teams: [], sessions: [], finished: [], helpers: [], waits: () => false, stalled: () => false, trees: {}, project: () => null, ...patch });

test("cada equipe tem um terreno, e o estado dele é o que mais pede atenção", () => {
  const root = task("raiz");
  const done = task("feita", { status: "completed" });
  const stuck = task("presa", { retry: { at: "" } });
  const team = { root, members: [{ task: done, depth: 1 }, { task: stuck, depth: 1 }] };
  const [plot] = world({ teams: [team], helpers: [helper("task:raiz"), helper("task:raiz", false), helper("task:outra")] });
  // Quem acabou vai para o fim: é o primeiro a sair se faltar lugar.
  expect(plot!.actors.map(({ name, mood }) => [name, mood])).toEqual([["raiz", null], ["presa", "retry"], ["feita", "resting"]]);
  expect(plot).toMatchObject({ state: "retry", title: "raiz" });
  expect(plot!.helpers).toHaveLength(1);
  expect(world({ teams: [team], waits: (other) => other.id === "raiz" })[0]).toMatchObject({ state: "waiting" });
  expect(world({ teams: [{ root: task("fila", { status: "queued" }), members: [] }] })[0]).toMatchObject({ state: "queued" });
});

test("sessões ganham o próprio terreno, e quem terminou divide um só, no fim", () => {
  const session = { ...activeSessionDefaults, agent: "codex", id: "s1", cwd: "/p", title: "No terminal", last_event_at: "", phase: "running" } as ActiveSession;
  const plots = world({ sessions: [session], finished: [task("a", { status: "completed" }), task("b", { status: "failed" })] });
  expect(plots.map(({ kind, state }) => [kind, state])).toEqual([["session", "running"], ["finished", "done"]]);
  expect(plots[1]!.actors.map(({ mood }) => mood)).toEqual(["resting", "failed"]);
  expect(world({})).toEqual([]);
});

test("os terrenos ficam em fileiras, cada um com a própria largura, alinhados por baixo e sem um cair sobre o outro", () => {
  const size = (key: string, width: number, height: number) => ({ key, width, height });
  const plots = [size("a", 100, 80), size("grande", 300, 160), size("c", 100, 80), size("d", 100, 80)];
  const at = worldLayout(plots, { top: 50, x: 10, y: 20 }, 3);
  const box = ({ key, width, height }: (typeof plots)[number]) => ({ left: at.get(key)!.x - width / 2, right: at.get(key)!.x + width / 2, top: at.get(key)!.y, bottom: at.get(key)!.y + height });
  const [a, big, c, d] = plots.map(box);
  expect([a!.bottom, big!.bottom, c!.bottom]).toEqual([210, 210, 210]);
  expect([big!.left - a!.right, c!.left - big!.right]).toEqual([10, 10]);
  expect(a!.left + c!.right).toBe(0);
  expect([d!.top, d!.left + d!.right]).toEqual([230, 0]);
});

test("numa equipe grande, quem espera o usuário fica à vista antes de quem só trabalha ou já acabou", () => {
  const members = Array.from({ length: 10 }, (_, i) => ({ task: task(`filho ${i}`, i < 4 ? { status: "completed" } : {}), depth: 1 }));
  const [plot] = world({ teams: [{ root: task("raiz"), members }], waits: (other) => other.id === "filho 9" });
  const names = plot!.actors.map((actor) => actor.name);
  expect(names.slice(0, 2)).toEqual(["raiz", "filho 9"]);
  expect(names.slice(-4)).toEqual(["filho 0", "filho 1", "filho 2", "filho 3"]);
});

test("quem parou de dar sinal cochila, e a equipe chama atenção por ele", () => {
  const team = { root: task("raiz"), members: [{ task: task("travada"), depth: 1 }] };
  const stalled = (other: Task) => other.id === "travada";
  const [plot] = world({ teams: [team], stalled });
  expect(plot).toMatchObject({ state: "stalled" });
  expect(plot!.actors.map(({ mood }) => mood)).toEqual([null, "stalled"]);
  // Esperar o usuário ou o provedor explica o silêncio.
  expect(world({ teams: [team], stalled, waits: stalled })[0]).toMatchObject({ state: "waiting" });
});

test("cada um sabe quem o delegou, e o filho de quem saiu fica com quem começou", () => {
  const members = [{ task: task("filho", { parent_id: "raiz" }), depth: 1 }, { task: task("neto", { parent_id: "filho" }), depth: 2 }, { task: task("perdido", { parent_id: "saiu" }), depth: 1 }];
  const [plot] = world({ teams: [{ root: task("raiz"), members }] });
  expect(Object.fromEntries(plot!.actors.map(({ name, parent }) => [name, parent]))).toEqual({ raiz: null, filho: "task:raiz", neto: "task:filho", perdido: "task:raiz" });
});

test("quem acaba bem comemora por um instante; quem falhou ou foi cancelado, não", () => {
  const finished_at = "2026-01-01T10:00:00Z";
  expect(partyEnd(task("a", { status: "completed", finished_at }))).toBe(Date.parse(finished_at) + PARTY_MS);
  expect(partyEnd(task("a", { status: "review", finished_at }))).toBeGreaterThan(0);
  expect([task("a", { status: "failed", finished_at }), task("a", { status: "cancelled", finished_at }), task("a"), undefined].map(partyEnd)).toEqual([0, 0, 0, 0]);
});

test("a equipe traz a última mensagem que alguém mandou", () => {
  const message = (id: string, sent_at: string | null, to: string) =>
    ({ id, sent_at, from: { kind: "task", id: "raiz" }, to: { kind: "task", id: to } }) as unknown as AgentMessage;
  const tree = (messages: AgentMessage[]) => ({ raiz: { root: { kind: "task", id: "raiz" }, nodes: [], messages, truncated: false } as CommsTree });
  const mail = (messages: AgentMessage[]) => world({ teams: [{ root: task("raiz"), members: [] }], trees: tree(messages) })[0]!.mail;
  // A que só foi vista chegando não tem de onde sair, e a data vale mais que a ordem.
  expect(mail([message("b", "2026-01-01T10:00:00.700Z", "neto"), message("a", "2026-01-01T10:00:00Z", "filho"), message("c", null, "outro")]))
    .toEqual({ id: "b", from: "task:raiz", to: "task:neto", at: Date.parse("2026-01-01T10:00:00.700Z") });
  expect(mail([])).toBeNull();
});

test("cada projeto tem a própria terra, e um projeto novo não muda a dos outros", () => {
  const project = (id: string, day: number) => ({ id, created_at: `2026-12-0${day}T00:00:00Z` });
  const before = landsOf([project("b", 2), project("a", 1)]);
  expect([...before]).toEqual([["a", 0], ["b", 1]]);
  const after = landsOf([project("novo", 3), project("a", 1), project("b", 2)]);
  expect([after.get("a"), after.get("b"), after.get("novo")]).toEqual([0, 1, 2]);
});

test("o facho sai da lâmpada e encosta nos dois lados da poça de luz", () => {
  const pool = { x: 100, y: 300, rx: 50, ry: 20 };
  const [lamp, ...sides] = beamPath({ x: 100, y: 0 }, pool)!.slice(1, -1).split("L").map((point) => point.split(" ").map(Number));
  expect(lamp).toEqual([100, 0]);
  // Um de cada lado, e os dois na borda da elipse.
  expect(sides.map(([x]) => Math.sign(x! - pool.x)).sort()).toEqual([-1, 1]);
  for (const [x, y] of sides) expect(((x! - pool.x) / pool.rx) ** 2 + ((y! - pool.y) / pool.ry) ** 2).toBeCloseTo(1, 2);
  expect(beamPath({ x: 100, y: 295 }, pool)).toBeNull();
});

test("a vista usa a tela toda, com quantas colunas couberem, e nada fica embaixo dos painéis", () => {
  const keys = ["a", "b", "c", "d"];
  const boxes = (columns: number): Box[] => [
    { x: -200, y: 0, width: 400, height: 300 },
    ...[...worldLayout(keys.map((key) => ({ key, width: 320, height: 350 })), { top: 300, x: 40, y: 50 }, columns).values()].map(({ x, y }) => ({ x: x - 160, y, width: 320, height: 350 })),
  ];
  const free = { x: 20, y: 20, width: 1300, height: 800 };
  const panels = { x: 10, y: 10, width: 410, height: 280 };
  const view = bestView(boxes, keys.length, free, panels)!;
  // Quatro numa fileira só ficam maiores do que três e um.
  expect(view.columns).toBe(4);
  for (const box of boxes(view.columns)) {
    const [left, top] = [view.x + box.x * view.zoom, view.y + box.y * view.zoom];
    const [right, bottom] = [left + box.width * view.zoom, top + box.height * view.zoom];
    expect(left >= free.x - 0.5 && top >= free.y - 0.5 && right <= free.x + free.width + 0.5 && bottom <= free.y + free.height + 0.5).toBe(true);
    expect(left >= panels.x + panels.width || top >= panels.y + panels.height).toBe(true);
  }
  // Sem painéis dá para ser no mínimo igual; sem espaço nenhum, quem chama decide.
  expect(bestView(boxes, keys.length, free, null)!.zoom).toBeGreaterThanOrEqual(view.zoom);
  expect(bestView(boxes, keys.length, { x: 0, y: 0, width: 200, height: 200 }, null)).toBeNull();
});
