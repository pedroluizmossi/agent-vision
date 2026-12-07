/** Nomes das variáveis `{{nome}}` do prompt, na ordem, sem repetir (mesma regra do daemon). */
export function templateVariables(text: string): string[] {
  const out: string[] = [];
  // Como no `template_vars.rs`: o `}}` seguinte a cada `{{` (`{{{x}}}` não é variável lá) e até 40 bytes em UTF-8,
  // não 40 unidades do JavaScript. Senão o app pede um valor que o daemon nunca põe no prompt.
  const bytes = new TextEncoder();
  let rest = text;
  for (let start = rest.indexOf("{{"); start !== -1; start = rest.indexOf("{{")) {
    const after = rest.slice(start + 2);
    const end = after.indexOf("}}");
    if (end === -1) break;
    const name = after.slice(0, end).trim();
    if (name && bytes.encode(name).length <= 40 && /^[\p{L}\p{N}_-]+$/u.test(name) && !out.includes(name)) out.push(name);
    rest = after.slice(end + 2);
  }
  return out;
}
