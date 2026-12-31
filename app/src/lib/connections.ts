// Conexões e skills (decisão 0013): ficam no daemon, que não avisa mudanças pelo barramento; as mutações
// daqui releem as listas. As regras de validação e de camadas são do daemon (`crates/core/src/connections.rs`);
// `resolveLayers` repete só a ordem das camadas, para o Delegar mostrar o que a tarefa vai receber.
import { useContext } from "react";
import { QueryClient, QueryClientContext, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { usePresets, useProjects } from "@/lib/daemon";
import { useWorkspaces } from "@/lib/workspaces";
import { api, type AgentKind, type Connection, type ConnectionInput, type Skill } from "@/api";

const CONNECTIONS = ["connections"] as const;
const SKILLS = ["skills"] as const;
const CLI_LINKS = ["cli-links"] as const;

export function useConnections(enabled = true) {
  return useQuery({ queryKey: CONNECTIONS, queryFn: api.connections, enabled, retry: false });
}

/** Os nomes de quem cita a conexão: é de onde apagar a tira. */
export function useConnectionRefs(name: string) {
  const cites = (list: { name: string; connections?: string[] }[] | undefined) =>
    (list ?? []).filter((item) => item.connections?.includes(name)).map((item) => item.name);
  return { presets: cites(usePresets().data), projects: cites(useProjects().data), workspaces: cites(useWorkspaces().data) };
}

export function useSaveConnection() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ previous, input }: { previous: string | null; input: ConnectionInput }) =>
      previous ? api.updateConnection(previous, input) : api.createConnection(input),
    // Renomear muda presets e projetos que citavam a conexão.
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: CONNECTIONS });
      void qc.invalidateQueries({ queryKey: ["presets"] });
      void qc.invalidateQueries({ queryKey: ["projects"] });
    },
  });
}

export function useDeleteConnection() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (name: string) => api.deleteConnection(name),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: CONNECTIONS });
      void qc.invalidateQueries({ queryKey: ["presets"] });
      void qc.invalidateQueries({ queryKey: ["projects"] });
    },
  });
}

export function useTestConnection() {
  return useMutation({ mutationFn: (input: ConnectionInput) => api.testConnection(input) });
}

export function useConnectionCandidates(enabled: boolean) {
  return useQuery({ queryKey: [...CONNECTIONS, "import"], queryFn: api.connectionCandidates, enabled, retry: false });
}

export function useConnectionUsage(days: number, enabled = true) {
  return useQuery({ queryKey: [...CONNECTIONS, "usage", days], queryFn: () => api.connectionUsage(days), enabled, retry: false });
}

export function useSkills(enabled = true) {
  return useQuery({ queryKey: SKILLS, queryFn: api.skills, enabled, retry: false });
}

// Com um nome no meio: a skill chamada `import` dividiria a chave com a lista de importação.
const skillKey = (name: string | null) => [...SKILLS, "detail", name] as const;

export function useSkill(name: string | null) {
  return useQuery({ queryKey: skillKey(name), queryFn: () => api.skill(name ?? ""), enabled: name != null, retry: false });
}

export function useSaveSkill() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: { name: string; rename?: string; content?: string; everywhere?: boolean; terminal?: boolean; create?: boolean }) =>
      body.create
        ? api.createSkill({ name: body.name, content: body.content ?? "", everywhere: !!body.everywhere, terminal: !!body.terminal })
        : api.updateSkill(body.name, { rename: body.rename, content: body.content, everywhere: body.everywhere, terminal: body.terminal }),
    onSuccess: (_, body) => {
      void qc.invalidateQueries({ queryKey: SKILLS });
      // Renomear troca o nome nos presets e projetos que citam a skill.
      if (body.rename) {
        void qc.invalidateQueries({ queryKey: ["presets"] });
        void qc.invalidateQueries({ queryKey: ["projects"] });
      }
    },
  });
}

/** Um arquivo da skill (além do SKILL.md). */
export function useSkillFile(name: string | null, path: string | null) {
  return useQuery({
    queryKey: [...skillKey(name), "file", path],
    queryFn: () => api.skillFile(name ?? "", path ?? ""),
    enabled: name != null && path != null,
    retry: false,
  });
}

export function useDeleteSkill() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (name: string) => api.deleteSkill(name),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: SKILLS });
      void qc.invalidateQueries({ queryKey: ["presets"] });
      void qc.invalidateQueries({ queryKey: ["projects"] });
    },
  });
}

export function useSkillCandidates(enabled: boolean) {
  return useQuery({ queryKey: [...SKILLS, "import"], queryFn: api.skillCandidates, enabled, retry: false });
}

export function useImportSkill() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ origin, name, path, target }: { origin: string; name: string; path?: string; target?: string }) =>
      api.importSkill(origin, name, { path, target }),
    onSuccess: () => void qc.invalidateQueries({ queryKey: SKILLS }),
  });
}

export function useCliLinks(enabled = true) {
  return useQuery({ queryKey: CLI_LINKS, queryFn: api.cliLinks, enabled, retry: false });
}

/** Uma CLI do painel: o Claude Code vem uma vez por conta. */
export interface CliTarget {
  agent: AgentKind;
  account?: string | null;
}

/** As mudanças nas CLIs (ligar, skill, eventos de sessão), lidas do cache pelo bloco das CLIs. */
export const CLI_CHANGE_KEY = ["cli-change"] as const;

export function useSetCliLink() {
  const qc = useQueryClient();
  return useMutation({
    mutationKey: [...CLI_CHANGE_KEY, "link"],
    mutationFn: ({ agent, on, account }: CliTarget & { on: boolean }) => api.setCliLink(agent, on, account),
    onSuccess: (links) => qc.setQueryData(CLI_LINKS, links),
  });
}

export function useSetCliSessionHooks() {
  const qc = useQueryClient();
  return useMutation({
    mutationKey: [...CLI_CHANGE_KEY, "hooks"],
    mutationFn: ({ agent, on, account }: CliTarget & { on: boolean }) => api.setCliSessionHooks(agent, on, account),
    onSuccess: (links) => {
      qc.setQueryData(CLI_LINKS, links);
      void qc.invalidateQueries({ queryKey: ["active-sessions"] });
    },
  });
}

export function useSetCliSkill() {
  const qc = useQueryClient();
  return useMutation({
    mutationKey: [...CLI_CHANGE_KEY, "skill"],
    mutationFn: ({ agent, on, account }: CliTarget & { on: boolean }) => api.setCliSkill(agent, on, account),
    onSuccess: (links) => qc.setQueryData(CLI_LINKS, links),
  });
}

// A conversa também é montada sem o cache do app (as prévias e os testes dela): ali nada é pedido.
const noClient = new QueryClient();

export function useTaskTools(id: string, enabled: boolean) {
  const qc = useContext(QueryClientContext);
  return useQuery(
    { queryKey: ["task-tools", id], queryFn: () => api.taskTools(id), enabled: !!qc && enabled, retry: false },
    qc ?? noClient,
  );
}

/**
 * Os nomes que uma tarefa recebe sem escolha no envio: os que valem em toda tarefa, os do projeto e os do
 * preset, nessa ordem e sem repetir; só os que existem. Mesma ordem de `connections::resolve` no core.
 */
export function resolveLayers(everywhere: string[], project: string[], preset: string[], existing: string[]): string[] {
  const out: string[] = [];
  for (const name of [...everywhere, ...project, ...preset]) {
    if (!out.includes(name) && existing.includes(name)) out.push(name);
  }
  return out;
}

/** As conexões que valem em toda tarefa (ligadas e marcadas). */
export function everywhereConnections(list: Connection[]): string[] {
  return list.filter((c) => c.enabled && c.everywhere).map((c) => c.name);
}

export function everywhereSkills(list: Skill[]): string[] {
  return list.filter((s) => s.everywhere).map((s) => s.name);
}

/**
 * Divide uma linha de comando em argumentos, como o shell faria com aspas simples e duplas e `\`, sem
 * expandir nada. O daemon roda o argv sem shell. O `\` só escapa espaço e aspas (e `$` e crase entre aspas duplas):
 * antes do resto ele é a barra de um caminho do Windows.
 */
export function splitCommand(line: string): string[] {
  const out: string[] = [];
  let current = "";
  let started = false;
  let quote: '"' | "'" | null = null;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (quote) {
      if (c === quote) quote = null;
      else if (c === "\\" && quote === '"' && /["$`]/.test(line[i + 1] ?? "")) current += line[++i];
      else current += c;
    } else if (c === "'" || c === '"') {
      quote = c;
      started = true;
    } else if (c === "\\" && /[\s'"]/.test(line[i + 1] ?? "")) {
      current += line[++i];
      started = true;
    } else if (/\s/.test(c)) {
      if (started) out.push(current);
      current = "";
      started = false;
    } else {
      current += c;
      started = true;
    }
  }
  if (started) out.push(current);
  return out;
}

/** O argv de volta numa linha, com aspas só onde precisa. */
export function joinCommand(argv: string[]): string {
  return argv.map((arg) => (arg === "" ? "''" : /[\s'"\\$`]/.test(arg) ? `'${arg.replace(/'/g, `'\\''`)}'` : arg)).join(" ");
}

/** `CHAVE=valor` por linha; linhas vazias e sem `=` ficam de fora. */
export function parseEnv(text: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const line of text.split("\n")) {
    const at = line.indexOf("=");
    if (at <= 0) continue;
    out[line.slice(0, at).trim()] = line.slice(at + 1);
  }
  return out;
}

export function formatEnv(env: Record<string, string> | undefined): string {
  return Object.entries(env ?? {})
    .map(([k, v]) => `${k}=${v}`)
    .join("\n");
}
