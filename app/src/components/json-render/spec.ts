import { autoFixSpec, createSpecStreamCompiler, formatSpecIssues, validateSpec, type Spec } from "@json-render/core";
import { catalog } from "./catalog";

export const MAX_SPEC = 64 * 1024;

const ELEMENT_KEYS = ["visible", "on", "repeat"];

/** `watch` dispara ações quando o estado muda, sem clique: um campo digitado mandaria mensagem sozinho. Nunca vale. */
function withoutWatch(spec: Spec): Spec {
  return {
    ...spec,
    elements: Object.fromEntries(Object.entries(spec.elements).map(([key, element]) => {
      if (!element || typeof element !== "object") return [key, element];
      const { watch: _, ...rest } = element;
      return [key, rest];
    })),
  } as Spec;
}

/**
 * O agent às vezes fecha o `value` cedo e deixa `visible` (ou `on`, `repeat`) solto na linha. A biblioteca ignora isso
 * calada, e tudo aparece ao mesmo tempo. A intenção é clara: volta para dentro do elemento.
 */
function rescue(line: string): string {
  if (!line.startsWith("{") || !line.endsWith("}")) return line;
  try {
    const { value, ...patch } = JSON.parse(line) as Record<string, unknown>;
    const loose = ELEMENT_KEYS.filter((key) => key in patch);
    if (!loose.length || !value || typeof value !== "object" || !/^\/elements\/[^/]+$/.test(String(patch.path))) return line;
    const element = { ...(value as Record<string, unknown>) };
    for (const key of loose) {
      element[key] ??= patch[key];
      delete patch[key];
    }
    return JSON.stringify({ ...patch, value: element });
  } catch {
    return line;
  }
}

/** O spec de um bloco ```spec: JSONL de patches (chega aos poucos) ou o objeto inteiro. */
export function compile(code: string): Spec | null {
  if (code.length > MAX_SPEC) return null;
  try {
    const whole = JSON.parse(code) as Spec & { op?: string };
    if (whole && typeof whole === "object" && !whole.op && whole.elements) return withoutWatch(whole);
  } catch { /* é JSONL, ou ainda está chegando */ }
  const compiler = createSpecStreamCompiler<Spec>();
  try {
    compiler.push(code.split("\n").map((l) => rescue(l.trim())).join("\n"));
    const spec = compiler.getResult();
    return spec?.root && spec.elements ? withoutWatch(spec) : null;
  } catch {
    return null;
  }
}

/** Conferência do spec pronto. Com erro, o app mostra o motivo e o texto cru. `error` vazio: recusado sem motivo legível. */
export function check(spec: Spec): { spec: Spec; error: string | null } {
  // A correção tira `watch` de dentro de `props` e o põe no elemento: filtra de novo.
  const fixed = withoutWatch(autoFixSpec(spec, { lossy: false }).spec);
  const { valid, issues } = validateSpec(fixed);
  if (!valid) return { spec: fixed, error: formatSpecIssues(issues) };
  const result = catalog.validate(fixed);
  return { spec: fixed, error: result.success ? null
    : (result.error?.issues.slice(0, 3).map((i) => `${i.path.join(".")}: ${i.message}`).join("; ") ?? "").slice(0, 400) };
}
