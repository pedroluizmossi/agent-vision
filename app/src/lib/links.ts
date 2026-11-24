import { tauriCore } from "@/lib/sessions";

/** Abre um link externo (issue, work item) no navegador do sistema. */
export function openExternal(url: string) {
  const core = tauriCore();
  if (core) return core.invoke<void>("open_url", { url });
  window.open(url, "_blank", "noopener,noreferrer");
  return Promise.resolve();
}
