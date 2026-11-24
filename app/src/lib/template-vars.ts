/** Nomes das variáveis `{{nome}}` do prompt, na ordem, sem repetir (mesma regra do daemon). */
export function templateVariables(text: string): string[] {
  const out: string[] = [];
  for (const match of text.matchAll(/\{\{([^{}]*)\}\}/g)) {
    const name = match[1].trim();
    if (name && name.length <= 40 && /^[\p{L}\p{N}_-]+$/u.test(name) && !out.includes(name)) out.push(name);
  }
  return out;
}
