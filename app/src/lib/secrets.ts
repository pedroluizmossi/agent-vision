// O que parece credencial num texto que vai para um aviso, onde ele aparece fora da conversa. As regras acompanham as do daemon
// (`crates/core/src/redaction.rs`), que filtra o que vai aos agents.
const TOKENS = new RegExp(
  "\\b(?:sk-|[sr]k_(?:live|test)_|whsec_|gsk_|gh[posur]_|github_pat_|gl(?:pat|rt)-|dckr_pat_|dop_v1_|lin_api_|shpat_|tskey-|ATATT3|xapp-\\d|xox[bpas]-|AKIA|ASIA|AIza|ya29\\.|hf_|npm_|pypi-)[\\w./+=-]{8,}"
  + "|\\beyJ[\\w-]+\\.[\\w-]+\\.[\\w-]+", "g");
const PRIVATE_KEY = /-----BEGIN [^-]*PRIVATE KEY[^-]*-----[\s\S]*?(?:-----END [^-]*-----|$)/g;
const BEARER = /\b((?:bearer|basic)\s+)[\w./+=-]{16,}/gi;
const URL_PASSWORD = /(:\/\/[^\s:/@]*:)[^\s/@]+(?=@)/g;
const FIELD = /((?:password|passwd|passphrase|secret|token|api[_-]?key|access[_-]?key|private[_-]?key|authorization|senha)[\w-]*["']?\s*[=:]\s*)(?:"[^"\n]{6,}"|'[^'\n]{6,}'|(?=[^\s,;]*[\d=+/])[^\s"',;&}]{6,})/gi;

export function hideSecrets(text: string): string {
  const hidden = "•••";
  return text
    .replace(PRIVATE_KEY, hidden)
    .replace(URL_PASSWORD, `$1${hidden}`)
    .replace(BEARER, `$1${hidden}`)
    .replace(TOKENS, hidden)
    .replace(FIELD, `$1${hidden}`);
}
