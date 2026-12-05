import { api, type Project } from "@/api";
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

/**
 * Caminho do Windows no formato do daemon. Com o daemon nativo do Windows (`os` de `GET /api/system`),
 * passa como está. Com o daemon no WSL2: uma pasta da distro (`\\wsl.localhost\Ubuntu\home\eu` ou
 * `\\wsl$\Ubuntu\...`) vira `/home/eu`, e uma unidade (`C:\x`) vira `/mnt/c/x`. Caminhos do Linux
 * passam como estão.
 */
export function daemonPath(path: string, daemonOs?: string): string {
  if (daemonOs === "windows") return path;
  const unc = /^\\\\(?:wsl\.localhost|wsl\$)\\[^\\]+(.*)$/i.exec(path);
  if (unc) return unc[1].replace(/\\/g, "/").replace(/\/+$/, "") || "/";
  const drive = /^([a-zA-Z]):(?:\\(.*))?$/.exec(path);
  if (drive) {
    const rest = (drive[2] ?? "").replace(/\\/g, "/").replace(/\/+$/, "");
    return `/mnt/${drive[1].toLowerCase()}${rest ? `/${rest}` : ""}`;
  }
  return path;
}

export async function pickDirectory(title: string): Promise<string | null> {
  const core = tauriCore();
  if (!core) return null;
  const picked = await core.invoke<string | string[] | null>("plugin:dialog|open", {
    options: { directory: true, multiple: false, title },
  });
  const path = Array.isArray(picked) ? (picked[0] ?? null) : picked;
  if (path === null) return null;
  // Sem resposta do daemon, segue a tradução do WSL (o daemon do Windows antes da versão nativa).
  const daemonOs = await api.system().then((system) => system.os, () => undefined);
  return daemonPath(path, daemonOs);
}
