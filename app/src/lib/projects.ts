import type { Project } from "@/api";
import { tauriCore } from "@/lib/sessions";

const trim = (path: string) => path.replace(/\/+$/, "") || "/";

// O projeto mais específico que contém `cwd`.
export function projectOf(cwd: string | null, projects: Project[]): Project | undefined {
  if (!cwd) return undefined;
  const dir = trim(cwd);
  let best: Project | undefined;
  for (const project of projects) {
    const root = trim(project.path);
    const inside = dir === root || dir.startsWith(root === "/" ? "/" : `${root}/`);
    if (inside && (!best || root.length > trim(best.path).length)) best = project;
  }
  return best;
}

export const canPickDirectory = () => Boolean(tauriCore());

export async function pickDirectory(title: string): Promise<string | null> {
  const core = tauriCore();
  if (!core) return null;
  const picked = await core.invoke<string | string[] | null>("plugin:dialog|open", {
    options: { directory: true, multiple: false, title },
  });
  return Array.isArray(picked) ? (picked[0] ?? null) : picked;
}
