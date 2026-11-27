// Integração com o code-index na visão do projeto: consulta (via daemon) e os prompts que o
// Delegar recebe a partir do que o índice aponta. O conteúdo do índice é dado não confiável:
// entra no prompt só como texto, e o prompt passa pela revisão de quem envia.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type CodeIndexLibUse, type CodeIndexOverview } from "@/api";
import { keys } from "@/lib/daemon";

/** O daemon também guarda por 5 minutos; aqui só evita refazer o pedido ao trocar de tela. */
const STALE_MS = 5 * 60_000;

export function useProjectCodeIndex(projectId: string) {
  const qc = useQueryClient();
  const query = useQuery({
    queryKey: keys.codeIndex(projectId),
    queryFn: () => api.projectCodeIndex(projectId),
    retry: false,
    staleTime: STALE_MS,
  });
  // "Atualizar" passa por cima do cache do daemon.
  const refresh = useMutation({
    mutationFn: () => api.projectCodeIndex(projectId, true),
    onSuccess: (data) => qc.setQueryData(keys.codeIndex(projectId), data),
  });
  return { ...query, refresh };
}

type Vulnerabilities = NonNullable<CodeIndexOverview["vulnerabilities"]>;

export interface VulnPromptLabels {
  /** Primeira linha, com o nome do repo. */
  intro: (repo: string) => string;
  /** O que o agent deve fazer depois da lista. */
  instructions: string;
}

/** Uma biblioteca: `lib@versão (GRAVIDADE): CVE-1, CVE-2`. */
export function vulnLabel(lib: Vulnerabilities["libs"][number]): string {
  const name = lib.version ? `${lib.lib}@${lib.version}` : lib.lib;
  const worst = lib.worst ? ` (${lib.worst})` : "";
  const ids = lib.ids.length ? `: ${lib.ids.join(", ")}` : "";
  return `${name}${worst}${ids}`;
}

/** Prompt do "Delegar correção": as bibliotecas vulneráveis e o que fazer com elas. */
export function vulnPrompt(repo: string, vulns: Vulnerabilities, labels: VulnPromptLabels): string {
  const list = vulns.libs.map((lib) => `- ${vulnLabel(lib)}`).join("\n");
  return `${labels.intro(repo)}\n\n${list}\n\n${labels.instructions}\n`;
}

/** Onde o HEAD local está em relação ao commit que o code-index indexou. */
export function drift(overview: CodeIndexOverview): "unknown" | "same" | "ahead" | "behind" | "diverged" {
  const local = overview.local;
  if (!local) return "unknown";
  if (local.ahead === 0 && local.behind === 0) return "same";
  if (local.behind === 0) return "ahead";
  if (local.ahead === 0) return "behind";
  return "diverged";
}

export interface LibPromptLabels {
  /** Primeira linha, com o nome do repo. */
  intro: (repo: string) => string;
  instructions: string;
}

/** `- lib: 1.0 → 1.2 (pom.xml:12)`; `origin` diz de qual repo a lib vem. */
export function libLine(lib: CodeIndexLibUse, origin?: string): string {
  const versions = lib.latest && lib.latest !== lib.version ? `${lib.version ?? "?"} → ${lib.latest}` : (lib.version ?? "?");
  const where = lib.path ? ` (${lib.line ? `${lib.path}:${lib.line}` : lib.path})` : "";
  const from = origin ? ` [${origin}]` : "";
  return `- ${lib.lib}: ${versions}${where}${from}`;
}

/** "Delegar atualização": as bibliotecas internas atrás da última versão neste repo. */
export function outdatedPrompt(repo: string, libs: CodeIndexOverview["outdated"], labels: LibPromptLabels): string {
  return `${labels.intro(repo)}\n\n${libs.map((l) => libLine(l, l.repo)).join("\n")}\n\n${labels.instructions}\n`;
}

/** "Delegar nos dependentes": o que um projeto que usa este repo precisa atualizar. */
export function dependentPrompt(source: string, libs: CodeIndexLibUse[], labels: LibPromptLabels): string {
  const behind = libs.filter((l) => l.behind);
  return `${labels.intro(source)}\n\n${(behind.length ? behind : libs).map((l) => libLine(l)).join("\n")}\n\n${labels.instructions}\n`;
}
