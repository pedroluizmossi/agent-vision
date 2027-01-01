// O YAML é a fonte da verdade do editor de workflows: o desenho e os campos são lidos dele, e cada mudança devolve o texto
// novo, com os comentários e a ordem no lugar. Quem diz se o arquivo vale é sempre o daemon (`POST /api/workflow-check`).
import { LineCounter, Pair, Scalar, YAMLSeq, isMap, isScalar, isSeq, parseDocument, visit, type Document } from "yaml";

export const STEP_TYPES = ["agent", "confirm", "tool", "reduce", "http", "command"] as const;
export type StepType = (typeof STEP_TYPES)[number] | "unknown";

export interface StepDoc {
  index: number;
  id: string;
  /** O nome escrito, ou o id. */
  label: string;
  type: StepType;
  /** A linha em que o passo começa, a partir de 1. */
  line: number;
  /** Os campos como o YAML os lê: texto, número, lista ou mapa. */
  fields: Record<string, unknown>;
  /** `undefined`: o passo não diz de quem depende. */
  needs?: string[];
}

export interface InputDoc {
  id: string;
  prompt: string;
  type: string;
  required: boolean;
  default: string;
  choices: string[];
}

export interface WorkflowDoc {
  /** O texto não é um YAML que dê para editar por aqui: só o próprio texto serve. */
  broken: boolean;
  title: string;
  description: string;
  maxDuration: string;
  maxParallel: string;
  inputs: InputDoc[];
  steps: StepDoc[];
}

type Path = (string | number)[];

const text = (value: unknown): string =>
  typeof value === "string" ? value : typeof value === "number" || typeof value === "boolean" ? String(value) : "";
const record = (value: unknown): Record<string, unknown> =>
  value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : {};
const texts = (value: unknown): string[] | undefined => (Array.isArray(value) ? value.map(text).filter(Boolean) : undefined);

/** O texto de um campo simples; `undefined` quando ele não existe ou é lista ou mapa. */
export function fieldText(fields: Record<string, unknown>, key: string): string | undefined {
  const value = fields[key];
  return value === undefined || value === null || typeof value === "object" ? undefined : text(value);
}

/** O tipo do passo, pela mesma regra do daemon: o `type` escrito ou o campo que só aquele tipo tem. */
function typeOf(fields: Record<string, unknown>): StepType {
  if (fields.type !== undefined) return STEP_TYPES.find((type) => type === fields.type) ?? "unknown";
  const has = (...keys: string[]) => keys.some((key) => fields[key] !== undefined);
  if (has("agent", "preset", "prompt")) return "agent";
  if (has("message")) return "confirm";
  if (has("op")) return "reduce";
  if (has("url")) return "http";
  if (has("run")) return "command";
  return has("tool") ? "tool" : "unknown";
}

const EMPTY: WorkflowDoc = { broken: true, title: "", description: "", maxDuration: "", maxParallel: "", inputs: [], steps: [] };

const usable = (doc: Document) => doc.errors.length === 0 && (doc.contents === null || isMap(doc.contents));

export function readWorkflow(source: string): WorkflowDoc {
  const lines = new LineCounter();
  const doc = parseDocument(source, { lineCounter: lines });
  if (!usable(doc)) return EMPTY;
  const root = record(doc.toJS());
  const limits = record(root.limits);
  const nodes = doc.get("steps");
  return {
    broken: false,
    title: text(root.title),
    description: text(root.description),
    maxDuration: text(limits.max_duration),
    maxParallel: text(limits.max_parallel),
    inputs: (Array.isArray(root.inputs) ? root.inputs : []).map(record).map((input) => ({
      id: text(input.id),
      prompt: text(input.prompt),
      type: text(input.type) || "string",
      required: input.required === true,
      default: text(input.default),
      choices: texts(input.choices) ?? [],
    })),
    steps: (Array.isArray(root.steps) ? root.steps : []).map((value, index) => {
      const fields = record(value);
      const node = isSeq(nodes) ? nodes.items[index] : undefined;
      const start = node && typeof node === "object" && "range" in node ? (node.range as [number] | null)?.[0] : undefined;
      const id = text(fields.id);
      return {
        index,
        id,
        label: text(fields.name) || id,
        type: typeOf(fields),
        line: start === undefined ? 0 : lines.linePos(start).line,
        fields,
        needs: texts(fields.needs),
      };
    }),
  };
}

// --- Grafo -----------------------------------------------------------------------------------------------------------

export type StepEdge = { source: number; target: number };

/** Se algum passo diz de quem depende. Sem `needs` em nenhum, cada passo depende do anterior. */
export const isGraph = (steps: readonly StepDoc[]) => steps.some((step) => step.needs !== undefined);

/** De quem o passo depende, escrito ou pela ordem. */
export function needsOf(steps: readonly StepDoc[], index: number): string[] {
  if (isGraph(steps)) return steps[index]?.needs ?? [];
  return index > 0 ? [steps[index - 1]!.id] : [];
}

export function stepEdges(steps: readonly StepDoc[]): StepEdge[] {
  const byId = new Map(steps.map((step) => [step.id, step.index]));
  return steps.flatMap((step) => [...new Set(needsOf(steps, step.index))].flatMap((need) => {
    const source = byId.get(need);
    return source === undefined || source === step.index ? [] : [{ source, target: step.index }];
  }));
}

/** A coluna de cada passo no desenho: 0 sem dependência, senão uma depois da dependência mais funda. */
export function stepLevels(count: number, edges: readonly StepEdge[]): number[] {
  const levels: (number | undefined)[] = Array.from({ length: count });
  const visiting = new Set<number>();
  const level = (i: number): number => {
    if (levels[i] !== undefined) return levels[i]!;
    // Num ciclo, que a conferência aponta, o desenho só não pode travar.
    if (visiting.has(i)) return 0;
    visiting.add(i);
    const from = edges.filter((edge) => edge.target === i).map((edge) => level(edge.source));
    visiting.delete(i);
    levels[i] = from.length === 0 ? 0 : 1 + Math.max(...from);
    return levels[i]!;
  };
  return Array.from({ length: count }, (_, i) => level(i));
}

/** Os passos que acabam antes de `index` começar, na ordem do arquivo. */
export function stepsBefore(steps: readonly StepDoc[], index: number): StepDoc[] {
  const edges = stepEdges(steps);
  const seen = new Set<number>();
  const visit = (i: number) => {
    for (const edge of edges) {
      if (edge.target !== i || seen.has(edge.source)) continue;
      seen.add(edge.source);
      visit(edge.source);
    }
  };
  visit(index);
  seen.delete(index);
  return steps.filter((step) => seen.has(step.index));
}

/** O que o texto de um passo pode citar entre `{{ }}`: as entradas e o que os passos anteriores deixaram. */
export function references(doc: WorkflowDoc, index: number): string[] {
  const step = doc.steps[index];
  const refs = doc.inputs.filter((input) => input.id).map((input) => `inputs.${input.id}`);
  if (step?.fields.for_each !== undefined) refs.unshift("item");
  for (const before of stepsBefore(doc.steps, index)) {
    if (before.type === "confirm" || !before.id) continue;
    if (before.fields.for_each !== undefined) {
      refs.push(`steps.${before.id}.outputs.result`);
      continue;
    }
    refs.push(`steps.${before.id}.output`);
    const output = record(before.fields.output);
    if (output.format === "json") {
      refs.push(...Object.keys(record(record(output.schema).properties)).map((key) => `steps.${before.id}.json.${key}`));
    }
  }
  return refs;
}

/** O passo de um problema, pelo caminho do campo (`steps[2].prompt`). */
export function stepOfPath(path: string): number | undefined {
  const match = /^steps\[(\d+)\]/.exec(path);
  return match ? Number(match[1]) : undefined;
}

// --- Escrita ---------------------------------------------------------------------------------------------------------

/** O YAML de volta, sem quebrar linha comprida e com a lista `[a, b]` como as pessoas a escrevem. */
function render(doc: Document): string {
  visit(doc, {
    Seq(_, node) {
      if (!node.flow) return;
      node.toString = function (...args) {
        return YAMLSeq.prototype.toString.apply(this, args).replace(/^\[ /, "[").replace(/ \]$/, "]");
      };
    },
  });
  return doc.toString({ lineWidth: 0 });
}

/** Aplica `edit` ao texto. Um YAML que não dá para ler volta como está. */
function change(source: string, edit: (doc: Document) => void): string {
  const doc = parseDocument(source);
  if (!usable(doc)) return source;
  edit(doc);
  return render(doc);
}

/** Uma linha fica simples; várias viram um bloco `|`, com uma quebra só no fim. */
function scalarOf(value: string | number | boolean, old?: Scalar): Scalar {
  const node = old ?? new Scalar(value);
  // O `""` de um campo ainda vazio não obriga o valor a ficar entre aspas.
  if (node.value === "") node.type = Scalar.PLAIN;
  const block = typeof value === "string" && value.includes("\n");
  node.value = block ? `${value.replace(/\n+$/, "")}\n` : value;
  if (block) node.type = Scalar.BLOCK_LITERAL;
  else if (typeof value !== "string" || node.type === Scalar.BLOCK_LITERAL || node.type === Scalar.BLOCK_FOLDED) node.type = Scalar.PLAIN;
  return node;
}

/** As chaves do topo na ordem em que se escreve um workflow: a que falta entra no lugar dela, e não no fim do arquivo. */
const TOP = ["version", "name", "title", "description", "inputs", "limits", "steps"];

function write(doc: Document, path: Path, value: unknown) {
  if (value === undefined) {
    if (doc.hasIn(path)) doc.deleteIn(path);
    return;
  }
  const [top, inner] = path;
  // `limits` que ainda não existe (ou está nulo/escalar) nasce inteiro, no lugar dele.
  if (path.length === 2 && typeof inner === "string" && !isMap(doc.get(top, true))) {
    write(doc, [top!], { [inner]: value });
    return;
  }
  // Garante que o nó pai em caminhos aninhados (ex.: passo ou entrada nulo `-`) seja um mapa antes de gravar.
  if (path.length > 2) {
    const parentPath = path.slice(0, -1);
    if (!isMap(doc.getIn(parentPath, true))) doc.setIn(parentPath, doc.createNode({}));
  }
  const old = doc.getIn(path, true);
  if ((typeof value !== "object" || value === null) && isScalar(old)) {
    scalarOf(value as string, old);
    return;
  }
  const node = typeof value === "object" && value !== null ? doc.createNode(value, { flow: true }) : scalarOf(value as string);
  if (isMap(old) || isSeq(old)) node.comment = old.comment;
  if (path.length === 1 && old === undefined && isMap(doc.contents) && typeof top === "string") {
    const rank = TOP.indexOf(top);
    const at = doc.contents.items.findIndex((pair) => TOP.indexOf(text(isScalar(pair.key) ? pair.key.value : pair.key)) > rank);
    doc.contents.items.splice(at < 0 ? doc.contents.items.length : at, 0, new Pair(new Scalar(top), node));
    return;
  }
  doc.setIn(path, node);
}

/** Grava `value` no caminho; `undefined` tira o campo. Lista e mapa novos ficam numa linha só. */
export const setIn = (source: string, path: Path, value: unknown): string => change(source, (doc) => write(doc, path, value));

/** Grava vários campos de um passo de uma vez (`undefined` tira). */
export const setStep = (source: string, index: number, fields: Record<string, unknown>): string =>
  change(source, (doc) => {
    for (const [key, value] of Object.entries(fields)) write(doc, ["steps", index, key], value);
  });

/** Grava ou remove um argumento de `steps[index].inputs`, preservando comentários e formato dos demais. */
export const setStepInput = (source: string, index: number, key: string, value: unknown): string =>
  change(source, (doc) => {
    const inputsPath: Path = ["steps", index, "inputs"];
    if (value === undefined) {
      if (doc.hasIn([...inputsPath, key])) doc.deleteIn([...inputsPath, key]);
      const map = doc.getIn(inputsPath, true);
      if (isMap(map) && map.items.length === 0) doc.deleteIn(inputsPath);
      return;
    }
    if (!isMap(doc.getIn(inputsPath, true))) write(doc, inputsPath, { [key]: value });
    else write(doc, [...inputsPath, key], value);
  });

/** Grava vários campos de uma entrada de uma vez (`undefined` tira). */
export const setInput = (source: string, index: number, fields: Record<string, unknown>): string =>
  change(source, (doc) => {
    for (const [key, value] of Object.entries(fields)) write(doc, ["inputs", index, key], value);
  });

/** Um id que ainda não existe: `base`, `base_2`, `base_3`... */
export function freeId(taken: readonly string[], base: string): string {
  if (!taken.includes(base)) return base;
  for (let n = 2; ; n++) if (!taken.includes(`${base}_${n}`)) return `${base}_${n}`;
}

/** Acrescenta um passo depois de `after` (sem ele, no fim). Num grafo, o passo novo depende desse. */
export function addStep(source: string, fields: Record<string, unknown>, after?: number): string {
  const { steps } = readWorkflow(source);
  const previous = steps[after ?? steps.length - 1];
  const all = isGraph(steps) && previous?.id ? { ...fields, needs: [previous.id] } : fields;
  return change(source, (doc) => {
    if (!isSeq(doc.get("steps"))) write(doc, ["steps"], []);
    const seq = doc.get("steps") as YAMLSeq;
    seq.flow = false;
    const node = doc.createNode(all);
    visit(node, { Seq: (_, list) => { list.flow = true; } });
    seq.items.splice(previous ? previous.index + 1 : seq.items.length, 0, node);
  });
}

/**
 * Tira o passo; quem dependia dele passa a depender de quem vinha antes. Se sai o último `needs` de um grafo, os que
 * sobram ganham `needs: []`: sem nenhum, cada um passaria a esperar o anterior.
 */
export function removeStep(source: string, index: number): string {
  const { steps } = readWorkflow(source);
  const gone = steps[index];
  if (!gone) return source;
  const rest = steps.filter((step) => step !== gone);
  return change(source, (doc) => {
    if (isGraph(steps) && !isGraph(rest)) {
      for (const step of rest.slice(1)) write(doc, ["steps", step.index, "needs"], []);
    }
    for (const step of steps) {
      if (!gone.id || !step.needs?.includes(gone.id)) continue;
      const needs = step.needs
        .flatMap((id) => (id === gone.id ? gone.needs ?? [] : [id]))
        .filter((id) => id !== step.id);
      write(doc, ["steps", step.index, "needs"], [...new Set(needs)]);
    }
    doc.deleteIn(["steps", index]);
  });
}

/** Troca o passo de lugar, na ordem do arquivo. */
export const moveStep = (source: string, from: number, to: number): string =>
  change(source, (doc) => {
    const seq = doc.get("steps");
    if (!isSeq(seq) || !seq.items[from] || !seq.items[to]) return;
    seq.items.splice(to, 0, ...seq.items.splice(from, 1));
  });

/** Troca de quem o passo depende. No primeiro `needs` de um workflow, a ordem que valia é escrita nos outros passos. */
export function setNeeds(source: string, index: number, needs: readonly string[]): string {
  const { steps } = readWorkflow(source);
  return change(source, (doc) => {
    if (!isGraph(steps)) {
      for (const step of steps.slice(1)) write(doc, ["steps", step.index, "needs"], [steps[step.index - 1]!.id]);
    }
    write(doc, ["steps", index, "needs"], [...needs]);
  });
}

const literal = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Troca `replace` em todo texto do arquivo. */
const everyText = (doc: Document, replace: (text: string) => string) =>
  visit(doc, { Scalar: (_, node) => { if (typeof node.value === "string") node.value = replace(node.value); } });

/** Troca o id de uma entrada e os `{{ inputs.<id> }}` que a citam. */
export function renameInput(source: string, index: number, id: string): string {
  const old = readWorkflow(source).inputs[index]?.id;
  if (old === undefined || old === id) return source;
  const cite = new RegExp(`\\binputs\\.${literal(old)}(?![A-Za-z0-9_])`, "g");
  return change(source, (doc) => {
    if (old !== "") everyText(doc, (text) => text.replace(cite, `inputs.${id}`));
    write(doc, ["inputs", index, "id"], id);
  });
}

/** Troca o id do passo e tudo o que o cita: `needs`, `reviews`, `{{ steps.<id>... }}` e as condições. */
export function renameStep(source: string, index: number, id: string): string {
  const old = readWorkflow(source).steps[index]?.id;
  if (old === undefined || old === id) return source;
  const cite = new RegExp(`\\bsteps\\.${literal(old)}(?=\\.)`, "g");
  const call = new RegExp(`\\b(failed|succeeded|skipped)\\((\\s*['"])${literal(old)}(['"]\\s*)\\)`, "g");
  return change(source, (doc) => {
    if (old !== "") {
      everyText(doc, (text) => text.replace(cite, `steps.${id}`).replace(call, `$1($2${id}$3)`));
      const steps = doc.get("steps");
      for (const step of isSeq(steps) ? steps.items : []) {
        if (!isMap(step)) continue;
        const reviews = step.get("reviews", true);
        if (isScalar(reviews) && reviews.value === old) reviews.value = id;
        const worktree = step.get("worktree", true);
        if (isScalar(worktree) && worktree.value === old) worktree.value = id;
        const needs = step.get("needs");
        for (const need of isSeq(needs) ? needs.items : []) if (isScalar(need) && need.value === old) need.value = id;
      }
    }
    write(doc, ["steps", index, "id"], id);
  });
}

export const addInput = (source: string, input: Record<string, unknown>): string =>
  change(source, (doc) => {
    if (!isSeq(doc.get("inputs"))) write(doc, ["inputs"], []);
    const seq = doc.get("inputs") as YAMLSeq;
    seq.flow = false;
    seq.items.push(doc.createNode(input, { flow: true }));
  });

export const removeInput = (source: string, index: number): string =>
  change(source, (doc) => {
    const seq = doc.get("inputs");
    if (!isSeq(seq)) return;
    seq.items.splice(index, 1);
    if (seq.items.length === 0) doc.delete("inputs");
  });
