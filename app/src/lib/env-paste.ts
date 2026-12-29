/**
 * Lista de variáveis de ambiente colada (o campo "Environment variables" do IntelliJ ou um `.env`):
 * pares `NOME=valor` separados por `;` ou por quebra de linha, com `export ` opcional e espaços em
 * volta ignorados. As aspas em volta do valor inteiro saem, como no `env_file` do daemon.
 *
 * Com quebra de linha, só ela separa e `;` fica no valor. Numa linha só, `;` separa apenas quando o que
 * vem depois é um nome em MAIÚSCULAS seguido de `=`, para não partir valores como
 * `jdbc:sqlserver://h:1433;databaseName=x;encrypt=true`. Nome repetido: o último vence.
 */
export interface ParsedEnvList {
  /** Em ordem da primeira aparição, com o último valor de cada nome. */
  vars: [string, string][];
  /** Trechos sem `=` ou com nome inválido; não entram. */
  invalid: string[];
}

const VALID_NAME = /^[A-Za-z_][A-Za-z0-9_]*$/;
const NEXT_VAR = /;(?=\s*(?:export\s+)?[A-Z_][A-Z0-9_]*\s*=)/;

export function parseEnvList(text: string): ParsedEnvList {
  const body = text.trim();
  const entries = body.includes("\n") ? body.split(/\r?\n/) : body.split(NEXT_VAR);
  const values = new Map<string, string>();
  const invalid: string[] = [];
  for (const raw of entries) {
    let entry = raw.trim();
    if (!entry || entry.startsWith("#")) continue;
    if (entry.startsWith("export ")) entry = entry.slice("export ".length).trim();
    // Um `;` sobrando no fim de uma linha (ou da lista) é separador, não valor.
    if (entry.endsWith(";")) entry = entry.slice(0, -1).trimEnd();
    if (!entry) continue;
    const eq = entry.indexOf("=");
    const name = eq < 0 ? entry : entry.slice(0, eq).trim();
    if (eq < 0 || !VALID_NAME.test(name)) {
      invalid.push(name || entry);
      continue;
    }
    const value = entry.slice(eq + 1).trim();
    values.set(name, /^(["'])([\s\S]*)\1$/.exec(value)?.[2] ?? value);
  }
  return { vars: [...values], invalid };
}

/** O texto colado num campo de nome parece uma lista de variáveis (e não só um nome). */
export function looksLikeEnvList(text: string): boolean {
  return text.includes("=") && parseEnvList(text).vars.length > 0;
}
