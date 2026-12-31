// Os links do assistente para dentro do app (ADR 0104): `av:open/<tela>` abre uma tela e `av:docs/<página>#<seção>` abre a
// documentação. O texto é de um agent: só estes dois formatos valem, e só para telas conhecidas. Abrir nunca muda nada.

const SCREENS = [
  "/", "/chat", "/orchestration", "/board", "/live", "/bots", "/agents", "/links", "/workflows", "/schedules", "/usage", "/store", "/tasks", "/search",
] as const;
export type AppScreen = (typeof SCREENS)[number];

export type AppLink =
  | { kind: "screen"; to: AppScreen }
  | { kind: "task" | "project"; id: string }
  | { kind: "doc"; target: string };

const ID = /^\/(tasks|projects)\/([0-9a-f]{8}-[0-9a-f-]{27})$/i;
/** Uma página de `docs/`, sem subir de pasta, com a âncora de uma seção. */
export const DOC_PATH = /^(?:[\w-]+\/)*[\w-]+\.md(?:#[\w-]+)?$/;

/** O destino de um endereço `av:`, ou `null` se ele não é um dos que o app abre. */
export function appLink(url: string): AppLink | null {
  if (url.startsWith("av:docs/")) {
    const target = url.slice("av:docs/".length);
    return DOC_PATH.test(target) ? { kind: "doc", target } : null;
  }
  if (!url.startsWith("av:open/")) return null;
  const path = url.slice("av:open".length);
  const found = ID.exec(path);
  if (found) return { kind: found[1]!.toLowerCase() === "tasks" ? "task" : "project", id: found[2]! };
  return (SCREENS as readonly string[]).includes(path) ? { kind: "screen", to: path as AppScreen } : null;
}
