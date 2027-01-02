// Um passo de workflow em outra máquina (ADR 0130), só as regras do editor: que máquina o YAML diz e o que falta liberar nela. Quem confere é o
// daemon, antes de a execução começar, e a máquina de novo em cada pedido.
import type { Catalog, Project, RemotePermission, SharedProject } from "@/api";
import { REMOTE_PERMISSIONS } from "@/lib/remote-tasks";
import { fieldText } from "@/lib/workflow-doc";

/** O que todo passo em outra máquina pede: mandar o pedido de correção e trocar os commits. */
const NEEDED: readonly RemotePermission[] = ["talk", "code"];

/** A entrada do workflow que um campo cita inteiro (`{{ inputs.maquina }}`). */
export const inputOf = (value: string): string | undefined => /^\{\{\s*inputs\.([A-Za-z0-9_]+)\s*\}\}$/.exec(value)?.[1];

/** Pelo nome, pelo id ou pelo começo dele, como na CLI. */
export function findNamed<T extends { id: string; name: string }>(list: readonly T[], value: string): T | undefined {
  const exact = list.find((item) => item.name === value) ?? list.find((item) => item.id === value);
  if (exact || !value) return exact;
  const begun = list.filter((item) => item.id.startsWith(value.toLowerCase()));
  return begun.length === 1 ? begun[0] : undefined;
}

/** O passo edita arquivos. Os nomes antigos do acesso total ainda valem no YAML. */
export const stepWrites = (fields: Record<string, unknown>) => ["full", "edit", "unattended"].includes(fieldText(fields, "permission") ?? "");

export interface MissingGrant {
  permissions: RemotePermission[];
  full: boolean;
  git: boolean;
}

/** O que falta no projeto para o passo rodar lá; `null`: nada. */
export function missingGrant(project: SharedProject, writes: boolean): MissingGrant | null {
  const permissions = NEEDED.filter((permission) => !project.permissions.includes(permission));
  const missing = { permissions, full: writes && !project.full, git: !project.git };
  return permissions.length || missing.full || missing.git ? missing : null;
}

/**
 * O comando que libera o que falta, para rodar na máquina. `share` troca o que estava liberado: o que já valia vai junto. O nome vem da máquina
 * e vai para um terminal, então só entra se for simples e único; senão, vai o id.
 */
export function shareCommand(project: SharedProject, projects: readonly SharedProject[], writes: boolean): string {
  const simple = /^[\p{L}\p{N}][\p{L}\p{N} ._-]*$/u.test(project.name) && projects.filter((other) => other.name === project.name).length === 1;
  const target = !simple ? project.id : project.name.includes(" ") ? `"${project.name}"` : project.name;
  const allow = REMOTE_PERMISSIONS.filter((permission) => NEEDED.includes(permission) || project.permissions.includes(permission));
  return `av machine share ${target} --allow ${allow.join(",")}${writes || project.full ? " --full" : ""}`;
}

/**
 * Os projetos de lá em que o passo pode cair. Sem `machine_project`, é o de mesmo nome do projeto da execução, que só se sabe ao rodar: valem
 * todos os que têm o nome de um daqui. Uma entrada também só se sabe ao rodar.
 */
export function stepProjects(catalog: Catalog, value: string, here: readonly Project[]): SharedProject[] {
  if (!value) return catalog.projects.filter((project) => here.some((own) => own.name === project.name));
  const found = inputOf(value) ? undefined : findNamed(catalog.projects, value);
  return found ? [found] : [];
}
