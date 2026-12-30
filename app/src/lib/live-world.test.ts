import { expect, test } from "vitest";
import type { ActiveSession, Task } from "@/api";
import type { LiveHelper } from "@/lib/live-board";
import { beamPath, liveWorld, worldLayout } from "@/lib/live-world";
import { activeSessionDefaults, taskDefaults } from "@/test/fixtures";

const task = (id: string, patch: Partial<Task> = {}) => ({ ...taskDefaults, id, agent: "claude_code", prompt: id, status: "running", ...patch }) as Task;
const helper = (parent: string, active = true) => ({ key: `helper:${parent}`, id: "h", agent: "claude_code", parent, title: null, text: null, at: "", active }) as LiveHelper;
const world = (patch: Partial<Parameters<typeof liveWorld>[0]>) => liveWorld({ teams: [], sessions: [], finished: [], helpers: [], waits: () => false, ...patch });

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

test("os terrenos ficam em fileiras de três, centradas, sem um cair sobre o outro", () => {
  const cell = { width: 100, height: 80, top: 50 };
  const at = worldLayout(["a", "b", "c", "d", "e"], cell);
  expect([at.get("a"), at.get("c")]).toEqual([{ x: -100, y: 50 }, { x: 100, y: 50 }]);
  expect(at.get("b")!.x).toBe(0);
  expect([at.get("d")!.x, at.get("e")!.x]).toEqual([-50, 50]);
  const spots = [...at.values()];
  for (const [i, a] of spots.entries()) for (const b of spots.slice(i + 1)) expect(Math.abs(a.x - b.x) >= cell.width || Math.abs(a.y - b.y) >= cell.height * 0.85).toBe(true);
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
