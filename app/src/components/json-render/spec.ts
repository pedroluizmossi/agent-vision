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

/** `props` e `children` esquecidos onde nada falta não são erro: o daemon também os aceita. */
function filled(spec: Spec): Spec {
  return { ...spec, elements: Object.fromEntries(Object.entries(spec.elements).map(([key, element]) => [key,
    element && typeof element === "object" ? { ...element, props: element.props ?? {}, children: element.children ?? [] } : element])) } as Spec;
}

/** O que os botões de um elemento fazem: `sends` fala com o agent; `views` só muda o que aparece. */
export function buttonRole(on: unknown): { sends: boolean; views: boolean } {
  const press = (on as { press?: unknown } | undefined)?.press;
  const names = (Array.isArray(press) ? press : [press]).map((step) => (step as { action?: string } | undefined)?.action);
  return { sends: names.includes("reply"), views: names.every((name) => name === "setState") };
}

/** Anota em cada botão o que ele faz: quem o desenha não recebe as ações. */
export function withRoles(spec: Spec): Spec {
  return { ...spec, elements: Object.fromEntries(Object.entries(spec.elements).map(([key, element]) => [key,
    element?.type === "Button" ? { ...element, props: { ...element.props, role: buttonRole(element.on) } } : element])) } as Spec;
}

const BORDERED = ["Card", "TaskCard", "Table", "Preview"];

/**
 * O conteúdo já se desenha com borda própria: um cartão, ou uma pilha ou grade só deles. A moldura do painel em volta viraria
 * cartão dentro de cartão. Roda também com o spec chegando: filho que falta não conta, e um ciclo não pode travar.
 */
export function bordersItself(spec: Spec): boolean {
  const seen = new Set<string>();
  const own = (key: string): boolean => {
    if (seen.has(key)) return false;
    seen.add(key);
    const element = spec.elements[key];
    if (!element) return false;
    if (BORDERED.includes(element.type)) return true;
    const children = element.children;
    return (element.type === "Stack" || element.type === "Grid") && Array.isArray(children) && children.length > 0 && children.every(own);
  };
  return own(spec.root);
}

/** Conferência do spec pronto. Com erro, o app mostra o motivo e o texto cru. `error` vazio: recusado sem motivo legível. */
export function check(spec: Spec): { spec: Spec; error: string | null } {
  // A correção tira `watch` de dentro de `props` e o põe no elemento: filtra de novo.
  const whole = filled(spec);
  // O que faria a biblioteca falhar em vez de recusar.
  const isObject = (value: unknown) => !!value && typeof value === "object" && !Array.isArray(value);
  const broken = Object.entries(whole.elements).find(([, e]) => !isObject(e) || !isObject(e.props) || !Array.isArray(e.children));
  if (broken) return { spec: whole, error: broken[0] };
  if (whole.state !== undefined && !isObject(whole.state)) return { spec: whole, error: "/state" };
  const fixed = withoutWatch(autoFixSpec(whole, { lossy: false }).spec);
  const lost = Object.entries(fixed.elements).find(([, e]) => e.repeat !== undefined && !(e.repeat as { statePath?: unknown } | null)?.statePath);
  if (lost) return { spec: fixed, error: `${lost[0]}: repeat` };
  const { valid, issues } = validateSpec(fixed);
  if (!valid) return { spec: fixed, error: formatSpecIssues(issues) };
  const result = catalog.validate(fixed);
  return { spec: fixed, error: result.success ? null
    : (result.error?.issues.slice(0, 3).map((i) => `${i.path.join(".")}: ${i.message}`).join("; ") ?? "").slice(0, 400) };
}
