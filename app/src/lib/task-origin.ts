// A origem gravada pelo daemon numa tarefa criada ou reenviada por um plugin: a chave de `meta`
// `<id do plugin>.by = "plugin"`, que só o daemon grava (o plugin não a escreve nem apaga).

const BY_PLUGIN = /^([a-z][a-z0-9-]{1,31})\.by$/;

/** O id do plugin que criou a tarefa, ou `null`. */
export function pluginOrigin(meta: Readonly<Record<string, string>> | undefined): string | null {
  for (const [key, value] of Object.entries(meta ?? {})) {
    const id = BY_PLUGIN.exec(key)?.[1];
    if (id && value === "plugin") return id;
  }
  return null;
}
