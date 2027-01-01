import commands from "@/bindings/dev-commands.json";

export type LiveLine = { seq: number; at?: string; kind: "user" | "agent" | "tool" | "error" | "result" | "thinking"; text: string };

/**
 * Keys estáveis para linhas do mural: o `seq` do evento, ou horário, tipo e texto (linhas das sessões locais,
 * que vêm sem `seq`). Uma linha nova ganha key nova e entra com a animação; as que ficam não animam de novo.
 */
export function lineKeys(lines: ReadonlyArray<{ kind: string; text: string; seq?: number | null; at?: string | null }>): string[] {
  const seen = new Map<string, number>();
  return lines.map((line) => {
    const base = line.seq != null ? `s${line.seq}` : `${line.at ?? ""}|${line.kind}|${line.text}`;
    const n = seen.get(base) ?? 0;
    seen.set(base, n + 1);
    return n ? `${base}#${n}` : base;
  });
}

type ActivityLine = { kind: string; text: string; seq?: number | null; at?: string | null };

/** Um item do cartão do mural: uma fala, ou um bloco de chamadas de ferramenta seguidas. */
export type ActivityItem<L extends ActivityLine> =
  | { key: string; kind: "tools"; tools: { key: string; name: string; detail: string; line: L }[] }
  | { key: string; kind: "line"; line: L };

/**
 * Agrupa as chamadas de ferramenta seguidas num bloco só, para a fala do agent não se misturar com elas.
 * O nome da ferramenta é a primeira palavra da linha; o resto é o resumo.
 */
export function activityItems<L extends ActivityLine>(lines: ReadonlyArray<L>): ActivityItem<L>[] {
  const keys = lineKeys(lines);
  const items: ActivityItem<L>[] = [];
  lines.forEach((line, i) => {
    const key = keys[i]!;
    if (line.kind !== "tool") {
      items.push({ key, kind: "line", line });
      return;
    }
    const space = line.text.indexOf(" ");
    const tool = {
      key,
      name: space < 0 ? line.text : line.text.slice(0, space),
      detail: space < 0 ? "" : line.text.slice(space + 1),
      line,
    };
    const last = items.at(-1);
    if (last?.kind === "tools") last.tools.push(tool);
    else items.push({ key: `tools:${key}`, kind: "tools", tools: [tool] });
  });
  return items;
}

/**
 * Ordem fixa do mural: quem começou antes vem antes, e o empate (ou quem não tem início conhecido, que vai
 * para o fim) se resolve pelo id. Nunca pela última atividade, senão os cartões trocam de lugar a cada linha
 * de log de qualquer agent.
 */
export function byStart<T extends { id: string; started_at: string | null }>(a: T, b: T): number {
  if (a.started_at !== b.started_at) {
    if (a.started_at === null) return 1;
    if (b.started_at === null) return -1;
    return Date.parse(a.started_at) - Date.parse(b.started_at);
  }
  return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
}

/** Opções entre o programa e o subcomando, cada uma com o valor dela: `mvn -B -pl loja test`. Não passa para outro comando. O valor nunca começa como uma
 * opção: se pudesse, cada opção entre aspas dobraria o tempo da busca. */
const OPTIONS = String.raw`(?:[ \t]+['"]?[-+][^\s;&|]*(?:[ \t]+(?!['"]?[-+])[^\s;&|]+)?)*`;

/** Acha um dos comandos que os perfis de linguagem do core reconhecem, em qualquer lugar do texto: depois de um `cd x &&`, num script. */
function commandPattern(list: { programs: string[]; args: string[] }[]): RegExp {
  const any = list.map(({ programs, args }) => {
    const program = String.raw`(?:${programs.join("|")})(?:\.(?:bat|cmd|exe))?`;
    return program + (args.length ? String.raw`${OPTIONS}[ \t]+${args.join(String.raw`[ \t]+`)}` : "");
  });
  return new RegExp(String.raw`\b(?:${any.join("|")})\b`, "i");
}

const TEST = commandPattern(commands.test);
const BUILD = commandPattern(commands.build);

export function toolAction(text: string) {
  const [name] = text.toLowerCase().split(/\s+/, 1);
  if (/^(bash|shell|exec|exec_command|run_command|command|terminal|powershell)$/.test(name)) {
    if (TEST.test(text)) return "test";
    if (/\b(?:tsc|typecheck)\b/i.test(text)) return "types";
    if (BUILD.test(text)) return "build";
    return "command";
  }
  if (/^(apply_patch|edit|write|multiedit|file_change|write_file)$/.test(name)) return "edit";
  if (/^(read|read_file|open_file)$/.test(name)) return "read";
  if (/^(grep|glob|search|rg)$/.test(name)) return "search";
  if (/^(wait|wait_agent|sleep)$/.test(name)) return "wait";
  if (name === "js") return "script";
  if (name.includes("browser")) return "browser";
  return "tool";
}

export function toolDetail(text: string) {
  const action = toolAction(text);
  const detail = text.includes(" ") ? text.slice(text.indexOf(" ") + 1) : "";
  if (action === "tool") return text.split(" ")[0];
  if (action === "edit" || action === "read") {
    const file = detail.match(/(?:^|[/\\\s])([^/\\\s]+\.[\w-]+)(?:\s|$)/);
    return file?.[1] ?? "";
  }
  if (["command", "types", "test", "build"].includes(action) && detail.length <= 60 && !/[{}\n]/.test(detail)) return detail;
  return "";
}
