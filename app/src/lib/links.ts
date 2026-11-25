import { tauriCore } from "@/lib/sessions";

export function externalHttpsUrl(url: string | null): URL | null {
  if (!url) return null;
  try {
    const parsed = new URL(url);
    return parsed.protocol === "https:" && !parsed.username && !parsed.password ? parsed : null;
  } catch {
    return null;
  }
}

/** Abre um link externo (issue, work item) no navegador do sistema. */
export function openExternal(url: string) {
  const core = tauriCore();
  if (core) return core.invoke<void>("open_url", { url });
  window.open(url, "_blank", "noopener,noreferrer");
  return Promise.resolve();
}
