import { relativeTo, trimPath } from "./paths";

/**
 * As partes de um bloco de trabalho da conversa: os passos (as chamadas do mesmo script do Code Mode do Claude Code) e
 * os comandos que só mudam nos argumentos. Num script, dezenas de chamadas iguais dizem menos que uma linha.
 */

export type Step<T> = { id: string; title?: string; items: T[] };

/**
 * Junta as chamadas pelo script que as fez, na ordem em que cada um apareceu: dois scripts ao mesmo tempo intercalam as
 * chamadas. Sem script, a chamada fica como está.
 */
export function stepsOf<T extends { script?: string }>(calls: T[], titles: Record<string, string> = {}): (Step<T> | T)[] {
  const steps = new Map<string, Step<T>>();
  const out: (Step<T> | T)[] = [];
  for (const call of calls) {
    if (!call.script) {
      out.push(call);
      continue;
    }
    let step = steps.get(call.script);
    if (!step) {
      step = { id: call.script, title: titles[call.script], items: [] };
      steps.set(step.id, step);
      out.push(step);
    }
    step.items.push(call);
  }
  return out;
}

export function isStep<T>(value: Step<T> | T): value is Step<T> {
  return typeof value === "object" && value != null && "items" in value;
}

/** A partir de quantos comandos parecidos eles viram uma linha. */
const ALIKE = 3;

const QUOTED = /'[^']*'|"(?:[^"\\]|\\.)*"/g;

/** O comando sem o que costuma variar entre repetições: textos entre aspas com espaço ou símbolo, e números. */
const shapeOf = (command: string) =>
  command.replace(QUOTED, (text) => (/^.[\w./:~-]*[A-Za-z][\w./:~-]*.$/.test(text) ? text : "…")).replace(/\b\d+(?:\.\d+)?\b/g, "…");

/** Os comandos que só mudam nos argumentos, juntos no lugar do primeiro; os outros, como estão. */
export function alikeCommands<T extends { command?: string }>(calls: T[]): (T | T[])[] {
  const groups = new Map<string, T[]>();
  for (const call of calls) {
    if (!call.command) continue;
    const shape = shapeOf(call.command);
    groups.set(shape, [...(groups.get(shape) ?? []), call]);
  }
  const done = new Set<T[]>();
  return calls.flatMap((call): (T | T[])[] => {
    const group = call.command ? groups.get(shapeOf(call.command))! : [];
    if (group.length < ALIKE) return [call];
    if (done.has(group)) return [];
    done.add(group);
    return [group];
  });
}

/** O `cd` do começo de um comando, com a pasta em um dos três grupos. */
export const LEADING_CD = /^\s*cd\s+(?:'([^']*)'|"([^"]*)"|(\S+))\s*(?:&&|;|\n)\s*/;

/**
 * O comando ou caminho como a linha da conversa o mostra: numa linha só, sem as pastas conhecidas (a worktree, o
 * repositório) na frente dos caminhos, sem o `cd` para uma delas e sem aspas à toa. O texto inteiro fica dentro da chamada.
 */
export function shortDetail(text: string, roots: ReadonlyArray<string | null | undefined>): string {
  const dirs = roots.filter((dir): dir is string => !!dir).map(trimPath).filter((dir) => dir.length > 1)
    .sort((a, b) => b.length - a.length);
  const cd = LEADING_CD.exec(text);
  const target = cd && (cd[1] ?? cd[2] ?? cd[3]!);
  let out = cd && dirs.some((dir) => relativeTo(target!, dir) === "") ? text.slice(cd[0].length) : text;
  for (const dir of dirs) out = out.replaceAll(`${dir}/`, "").replaceAll(`${dir}\\`, "");
  return out.replace(/(^|\s)'([\w./:=~-]+)'(?=\s|$)/g, "$1$2").replace(/\s+/g, " ").trim();
}
