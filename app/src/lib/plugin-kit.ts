/** A versão do kit que este app entrega. Uma mudança incompatível vira a 2, e a 1 continua. */
const VERSION = "1";

/** A versão do kit que a tela pede com `<meta name="agent-vision-ui" content="1">`, ou `null`. */
export function requestedKit(html: string): string | null {
  // Lido como documento, e não por texto: um exemplo dentro de um script ou de um comentário não é um pedido.
  if (!html.includes("agent-vision-ui")) return null;
  return new DOMParser().parseFromString(html, "text/html").querySelector('meta[name="agent-vision-ui"]')?.getAttribute("content")?.trim().slice(0, 16) ?? null;
}

export class UnknownKitError extends Error {
  constructor(readonly version: string) {
    super(version);
  }
}

/** O HTML com o kit antes de tudo. O script vai como texto em JSON: nada dentro dele fecha a tag. */
export async function withPluginKit(html: string, version: string): Promise<string> {
  if (version !== VERSION) throw new UnknownKitError(version);
  const { default: script } = await import("virtual:av-plugin-kit");
  return `<script>(0, eval)(${JSON.stringify(script).replaceAll("<", "\\u003c")});</script>${html}`;
}
