import { expect, test } from "vitest";
import type { TaskEvent } from "@/api";
import { planOf, visiblePlan, type AgentPlan, type PlanContext } from "./plan";
import { createTranscript } from "./transcript";

const ts = "2026-12-01T00:00:00Z";
const transcript = (events: object[]) =>
  createTranscript().update(events.map((e, i) => ({ task_id: "t", seq: i + 1, ts, ...e }) as TaskEvent));

test("o plano do Claude Code sai do TaskCreate (com o número do resultado) e do TaskUpdate", () => {
  const messages = transcript([
    { type: "user_message", text: "faça chá" },
    { type: "tool_call", id: "a", name: "TaskCreate", input: { subject: "Ferver a água", activeForm: "Fervendo" } },
    { type: "tool_result", id: "a", output: "Task #1 created successfully: Ferver a água", is_error: false },
    { type: "tool_call", id: "b", name: "TaskCreate", input: { subject: "Servir" } },
    { type: "tool_result", id: "b", output: "Task #2 created successfully: Servir", is_error: false },
    { type: "tool_call", id: "c", name: "TaskCreate", input: { subject: "Falhou" } },
    { type: "tool_result", id: "c", output: "erro", is_error: true },
    { type: "tool_call", id: "d", name: "TaskUpdate", input: { taskId: "1", status: "completed" } },
    { type: "tool_call", id: "e", name: "TaskUpdate", input: { taskId: "2", status: "in_progress", subject: "Servir na xícara" } },
    { type: "tool_call", id: "f", name: "TaskUpdate", input: { taskId: "9", status: "completed" } },
  ]);
  expect(planOf(messages)?.items).toEqual([
    { text: "Ferver a água", status: "completed" },
    { text: "Servir na xícara", status: "in_progress" },
  ]);
});

test("o TodoWrite e o plano do Codex trocam a lista inteira, e apagar tira o passo", () => {
  const messages = transcript([
    { type: "tool_call", id: "a", name: "TodoWrite", input: { todos: [{ content: "ler", status: "completed" }, { content: "mudar", status: "in_progress" }, { content: "" }] } },
    { type: "result", text: "ok", is_error: false, cost_usd: null, duration_ms: null },
    { type: "user_message", text: "continue" },
    { type: "plan", items: [{ text: "testar", status: "pending" }] },
  ]);
  expect(planOf(messages)?.items).toEqual([{ text: "testar", status: "pending" }]);
  expect(planOf(transcript([{ type: "user_message", text: "oi" }]))).toBeNull();
  const removed = transcript([
    { type: "tool_call", id: "a", name: "TaskCreate", input: { subject: "único" } },
    { type: "tool_result", id: "a", output: "Task #1 created successfully: único", is_error: false },
    { type: "tool_call", id: "b", name: "TaskUpdate", input: { taskId: "1", status: "deleted" } },
  ]);
  expect(planOf(removed)).toBeNull();
});

const user = { type: "user_message", text: "vai" };
/** A chamada e o resultado dela, como chegam no log. */
const call = (id: string, input: object, { error = false, ...extra }: { error?: boolean; parent?: string } = {}) => [
  { type: "tool_call", id, name: "mcp__agent_vision__update_plan", input, ...extra },
  { type: "tool_result", id, output: error ? "recusado" : "ok", is_error: error },
];
const next = (id: string) => call(id, { advance: true });
const end = (is_error = false) => ({ type: "result", text: "", is_error });
const statuses = (...events: object[]) => planOf(transcript([user, ...events]))?.items.map((i) => i.status);
const steps = call("a", { steps: ["ler", "mudar", "testar"] });
const last = [...steps, ...next("b"), ...next("c")];

test("a update_plan do agent-vision: lista inteira, avanço, replanejamento e o último passo fecha com o turno", () => {
  expect(statuses(...steps)).toEqual(["in_progress", "pending", "pending"]);
  expect(statuses(...steps, ...next("b"))).toEqual(["completed", "in_progress", "pending"]);
  // O plano de um subagent e o avanço sem plano não mexem em nada.
  expect(statuses(...steps, ...call("s", { steps: ["outro"] }, { parent: "x" }))).toEqual(["in_progress", "pending", "pending"]);
  expect(statuses(...next("b"))).toBeUndefined();
  expect(statuses(...steps, ...call("b", { steps: ["ler", "refazer"], current: 2 }))).toEqual(["completed", "in_progress"]);
  expect(statuses(...last, end())).toEqual(["completed", "completed", "completed"]);
  expect(statuses(...last, end(true))).toEqual(["completed", "completed", "in_progress"]);
  expect(statuses(...steps, ...next("b"), end())).toEqual(["completed", "in_progress", "pending"]);
});

test("a chamada da update_plan recusada, ou com um passo que não existe, não muda o plano", () => {
  const start = ["in_progress", "pending", "pending"];
  expect(statuses(...steps, ...call("b", { steps: ["x", "y"], current: 5 }, { error: true }))).toEqual(start);
  expect(statuses(...steps, ...call("b", { steps: Array(13).fill("x") }, { error: true }))).toEqual(start);
  expect(statuses(...steps, ...call("b", { current: 9 }))).toEqual(start);
});

test("a update_plan vale já na chamada, enquanto espera o comando ao lado, e deixa de valer se for recusada", () => {
  const waiting = [...steps, { type: "tool_call", id: "sh", name: "Bash", input: { command: "make" } }, next("b")[0]!];
  expect(statuses(...waiting)).toEqual(["completed", "in_progress", "pending"]);
  // Dois avanços à espera contam os dois; o resultado do primeiro não o conta de novo.
  expect(statuses(...waiting, next("c")[0]!)).toEqual(["completed", "completed", "in_progress"]);
  expect(statuses(...waiting, next("c")[0]!, next("b")[1]!)).toEqual(["completed", "completed", "in_progress"]);
  expect(statuses(...waiting, call("b", {}, { error: true })[1]!)).toEqual(["in_progress", "pending", "pending"]);
  // O turno acabou sem ela rodar.
  expect(statuses(...waiting, end())).toEqual(["in_progress", "pending", "pending"]);
});

test("o último passo da update_plan só fecha no turno em que o plano andou e que não terminou perguntando", () => {
  const open = ["completed", "completed", "in_progress"];
  expect(statuses(...last, end(true), user, { type: "message", text: "É isso." }, end())).toEqual(open);
  expect(statuses(...last, { type: "message", text: "Pergunta: qual porta?" }, end())).toEqual(open);
  expect(statuses(...last, { type: "tool_call", id: "q", name: "mcp__agent_vision__question_create", input: { text: "Qual porta?" } }, end())).toEqual(open);
  // Noutro turno, o avanço explícito o fecha.
  expect(statuses(...last, end(true), user, ...next("d"), end())).toEqual(["completed", "completed", "completed"]);
  // A regra é só da `update_plan`.
  expect(statuses(...last, end(true), user, { type: "tool_call", id: "t", name: "TodoWrite", input: { todos: [{ content: "um", status: "in_progress" }] } }, end())).toEqual(["in_progress"]);
});

const cancelled = { type: "status", status: "cancelled" };
const turn = (text = "Feito.") => [user, { type: "message", text }, end()];
const phase = (events: object[], context?: PlanContext) => planOf(transcript([user, ...events]), context)?.phase;
const at = (minute: number) => `2026-12-01T00:${String(minute).padStart(2, "0")}:00Z`;

test("o plano esquecido sai de cena: criado, interrompido e três turnos concluídos sem atualização", () => {
  const interrupted = [...steps, cancelled];
  expect(phase(steps)).toBe("active");
  expect(phase(interrupted)).toBe("active");
  expect(phase([...interrupted, ...turn()])).toBe("ended");
  // O turno seguinte só decide quando acaba.
  expect(phase([...interrupted, ...turn(), user])).toBe("ended");
  expect(phase([...interrupted, ...turn(), ...turn()])).toBe("stale");
  const all = [...interrupted, ...turn(), ...turn(), ...turn()];
  expect(phase(all)).toBe("stale");
  // Nada foi marcado no lugar do agent.
  expect(statuses(...all)).toEqual(["in_progress", "pending", "pending"]);
  // O agent voltou ao plano, já na chamada; recusada, ela não conta.
  expect(phase([...all, user, next("b")[0]!])).toBe("active");
  expect(phase([...all, user, ...next("b")])).toBe("active");
  expect(phase([...all, user, ...call("b", { advance: true }, { error: true })])).toBe("stale");
  expect(phase([...all, user, ...next("b"), end()])).toBe("ended");
});

test("falha, limite de passos e cancelamento depois do resultado não encerram o plano", () => {
  expect(phase([...steps, end(true)])).toBe("active");
  expect(phase([...steps, { ...end(), stop: "max_turns" }])).toBe("active");
  expect(phase([...steps, end(), cancelled])).toBe("active");
  expect(phase([...steps, end(), { type: "status", status: "completed" }])).toBe("ended");
});

test("a regra vale para o plano das outras CLIs e para o TaskCreate; a mesma foto de novo não conta como atualização", () => {
  const plan = (status: string) => ({ type: "plan", items: [{ text: "ler", status }, { text: "mudar", status: "pending" }] });
  expect(phase([plan("in_progress"), end()])).toBe("ended");
  expect(phase([plan("in_progress"), end(), user, plan("in_progress"), end()])).toBe("stale");
  expect(phase([plan("in_progress"), end(), user, plan("completed"), end()])).toBe("ended");
  const created = [
    { type: "tool_call", id: "a", name: "TaskCreate", input: { subject: "Ferver" } },
    { type: "tool_result", id: "a", output: "Task #1 created successfully: Ferver", is_error: false },
    end(),
  ];
  expect(phase(created)).toBe("ended");
  expect(phase([...created, ...turn()])).toBe("stale");
  expect(phase([...created, ...turn(), user, { type: "tool_call", id: "b", name: "TaskUpdate", input: { taskId: "1", status: "in_progress" } }])).toBe("active");
});

test("o plano todo feito sai com o turno, e não volta no pedido seguinte", () => {
  expect(phase([...last, end()])).toBe("stale");
  expect(phase([...last, end(), user])).toBe("stale");
});

test("pergunta aberta mantém o plano, e a resposta dela deixa o turno seguinte decidir", () => {
  const question = (state: "open" | "answered", number = 1) => ({ number, text: "Qual porta?", options: [], state, created_at: ts });
  const status = "completed" as const;
  expect(phase([...steps, { type: "message", text: "Pergunta: qual porta?" }, end()])).toBe("active");
  expect(phase([...steps, end(), ...turn()], { task: { status, questions: [question("open")] } })).toBe("active");
  const answer = { type: "user_message", text: "80", parts: [{ type: "answer", number: 1, question: "Qual porta?" }] };
  const answered = { task: { status, questions: [question("answered")] } };
  expect(phase([...steps, end(), ...turn(), answer], answered)).toBe("active");
  expect(phase([...steps, end(), ...turn(), answer, end()], answered)).toBe("ended");
  // Respondida sem mensagem: o agent leu a resposta no próprio turno.
  expect(phase([...steps, end()], answered)).toBe("ended");
  // A pergunta de outro assunto não traz de volta o plano velho.
  const later = { ...question("open"), created_at: at(9) };
  expect(phase([...steps, end(), ...turn(), ...turn().map((e) => ({ ...e, ts: at(10) }))], { task: { status, questions: [later] } })).toBe("stale");
});

test("subtarefa rodando mantém o plano, e a entrega dela deixa o turno seguinte decidir", () => {
  const events = [...steps, { ...end(), ts: at(5) }];
  const child = { status: "running" as const, created_at: at(1), finished_at: null };
  const done = { status: "completed" as const, created_at: at(1), finished_at: at(8) };
  expect(phase(events, { task: { status: "waiting" }, subtasks: [child] })).toBe("active");
  const delivered = [...events, { type: "delivery", items: [], ts: at(9) }];
  expect(phase(delivered, { task: { status: "running" }, subtasks: [done] })).toBe("active");
  expect(phase([...delivered, { ...end(), ts: at(10) }], { task: { status: "completed" }, subtasks: [done] })).toBe("ended");
  // A que acabou antes do fim do turno não segura nada, nem a aberta depois.
  expect(phase(events, { task: { status: "completed" }, subtasks: [{ ...done, finished_at: at(3) }] })).toBe("ended");
  expect(phase(events, { task: { status: "completed" }, subtasks: [{ ...child, created_at: at(6) }] })).toBe("ended");
});

test("comando em segundo plano mantém o plano até ele acabar", () => {
  const background = (...ids: string[]) => ({ type: "background_tasks", tasks: ids.map((task_id) => ({ task_id, kind: "local_bash", description: "make" })) });
  const running = { task: { status: "running" as const } };
  const completed = { task: { status: "completed" as const } };
  const held = [...steps, background("b1"), end()];
  expect(phase(held, running)).toBe("active");
  expect(phase([...held, background()], running)).toBe("active");
  expect(phase([...held, background(), { type: "cli_turn" }], running)).toBe("active");
  expect(phase([...held, background(), { type: "cli_turn" }, end()], completed)).toBe("ended");
  // Acabou sem abrir outro turno.
  expect(phase([...held, background()], completed)).toBe("ended");
  expect(phase([...steps, background("b1"), background(), end()], running)).toBe("ended");
});

test("o turno que só corrige um painel não conta como outro pedido", () => {
  const fix = { type: "panel_refused", problems: [], attempt: 1, max: 2 };
  expect(phase([...steps, end(), fix, end()])).toBe("ended");
  expect(phase([...steps, end(), fix, end(), ...turn()])).toBe("stale");
});

test("o plano dispensado some, segue o mesmo ao andar, e um plano novo aparece", () => {
  const read = (...events: object[]) => planOf(transcript([user, ...events]))!;
  const first = read(...steps, end());
  const shown = (plan: AgentPlan, running = false) => visiblePlan(plan, { dismissed_plan: first.id }, running);
  expect(visiblePlan(first, {}, false)).toBe(first);
  expect(shown(first)).toBeNull();
  // Andar, repetir a lista ou tirar um passo é o mesmo plano.
  expect(shown(read(...steps, end(), user, ...next("b")), true)).toBeNull();
  expect(shown(read(...steps, end(), user, ...call("b", { steps: ["ler", "testar"], current: 2 })), true)).toBeNull();
  const other = read(...steps, end(), user, ...call("b", { steps: ["publicar"] }));
  expect(shown(other, true)).toBe(other);
  // Também já na chamada que ainda espera o resultado.
  const waiting = read(...steps, end(), user, call("b", { steps: ["publicar"] })[0]!);
  expect(waiting.id).toBe(other.id);
  // A mesma lista depois de um plano completo é outro plano.
  const again = read(...last, end(), user, ...call("z", { steps: ["ler", "mudar", "testar"] }));
  expect(again.id).not.toBe(first.id);
});
