/**
 * Teclas como texto: um acorde é `mod+shift+k`, `g`, `arrowdown` ou `?` (`mod` é Ctrl, ou ⌘ no
 * macOS); um atalho é uma sequência de acordes separados por espaço (`g h`). Tudo aqui é puro.
 */
export type Chord = string;

/** Onde um atalho vale: o app todo, o quadro, o editor, o terminal ou uma tool window. */
export type Scope = string;

export const GLOBAL_SCOPE = "global";

const MODIFIERS = ["mod", "alt", "shift"] as const;
const MODIFIER_KEYS = new Set(["control", "shift", "alt", "meta", "altgraph", "os", "capslock"]);

type KeyLike = Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">;

/** Shift só conta em letras, números e teclas com nome: em `?` ou `!` ele já está no caractere. */
const shiftCounts = (name: string) => name.length > 1 || /^[a-z0-9]$/.test(name);

export function chordOf(event: KeyLike): Chord | null {
  if (!event.key || MODIFIER_KEYS.has(event.key.toLowerCase())) return null;
  let name = event.key === " " ? "space" : event.key.toLowerCase();
  // Com Alt (Option no macOS) a tecla vira outro caractere; vale a posição física.
  if (event.altKey) {
    const digit = /^Digit(\d)$/.exec(event.code)?.[1];
    const letter = /^Key([A-Z])$/.exec(event.code)?.[1];
    if (digit) name = digit;
    else if (letter) name = letter.toLowerCase();
  }
  const parts: string[] = [];
  if (event.ctrlKey || event.metaKey) parts.push("mod");
  if (event.altKey) parts.push("alt");
  if (event.shiftKey && shiftCounts(name)) parts.push("shift");
  parts.push(name);
  return parts.join("+");
}

/** Põe os modificadores na ordem certa e em minúsculas: `Shift+Mod+K` vira `mod+shift+k`. */
export function normalizeChord(text: string): Chord {
  const [parts, name] = splitChord(text.trim().toLowerCase());
  const mods = MODIFIERS.filter((m) => parts.includes(m) || (m === "mod" && (parts.includes("ctrl") || parts.includes("cmd"))));
  return [...mods, name === " " ? "space" : name].join("+");
}

/** Modificadores e tecla. A própria tecla `+` vem no fim (`mod++`, ou só `+`): não é separador. */
function splitChord(chord: string): [string[], string] {
  const plus = chord === "+" || chord.endsWith("++");
  const parts = (plus ? chord.slice(0, -1) : chord).split("+").filter(Boolean);
  return plus ? [parts, "+"] : [parts, parts.pop() ?? ""];
}

export function parseBinding(binding: string): Chord[] {
  return binding.trim().split(/\s+/).filter(Boolean).map(normalizeChord);
}

export const isModified = (chord: Chord) => chord.startsWith("mod+") || chord.startsWith("alt+") || /^f\d+$/.test(chord);

const KEY_LABEL: Record<string, string> = {
  arrowdown: "↓",
  arrowup: "↑",
  arrowleft: "←",
  arrowright: "→",
  escape: "Esc",
  enter: "Enter",
  space: "Space",
  backspace: "Backspace",
  tab: "Tab",
  delete: "Del",
};

export function formatChord(chord: Chord, apple: boolean): string {
  const [parts, name] = splitChord(chord);
  const key = KEY_LABEL[name] ?? name.toUpperCase();
  const mods = parts.map((m) =>
    m === "mod" ? (apple ? "⌘" : "Ctrl") : m === "alt" ? (apple ? "⌥" : "Alt") : apple ? "⇧" : "Shift",
  );
  return apple ? [...mods, key].join("") : [...mods, key].join("+");
}

/** Um `<kbd>` por acorde: `g h` vira `["G", "H"]`. */
export function formatBinding(binding: string, apple: boolean): string[] {
  return parseBinding(binding).map((chord) => formatChord(chord, apple));
}

export interface BindingSource {
  id: string;
  keys?: readonly string[];
  scope?: Scope;
}

export interface Binding {
  action: string;
  sequence: Chord[];
  scope: Scope;
}

/** Atalhos que o usuário mudou: lista vazia tira o atalho; ausente, vale o padrão. */
export type Keymap = Record<string, string[]>;

export const keysOf = (action: BindingSource, keymap: Keymap): readonly string[] => keymap[action.id] ?? action.keys ?? [];

export function bindingsFor(actions: readonly BindingSource[], keymap: Keymap): Binding[] {
  return actions.flatMap((action) =>
    keysOf(action, keymap)
      .map(parseBinding)
      .filter((sequence) => sequence.length > 0)
      .map((sequence) => ({ action: action.id, sequence, scope: action.scope ?? GLOBAL_SCOPE })),
  );
}

const startsWith = (sequence: readonly Chord[], prefix: readonly Chord[]) =>
  prefix.length <= sequence.length && prefix.every((chord, i) => sequence[i] === chord);

/**
 * Os atalhos que a sequência digitada fecha, do escopo mais interno para fora (`scopes` vem do
 * foco para fora e termina em `global`), e se ela ainda pode crescer até outro atalho.
 */
export function matchBindings(
  bindings: readonly Binding[],
  sequence: readonly Chord[],
  scopes: readonly Scope[],
): { exact: Binding[]; prefix: boolean } {
  const active = bindings.filter((b) => scopes.includes(b.scope));
  const exact = active
    .filter((b) => b.sequence.length === sequence.length && startsWith(b.sequence, sequence))
    .sort((a, b) => scopes.indexOf(a.scope) - scopes.indexOf(b.scope));
  const prefix = active.some((b) => b.sequence.length > sequence.length && startsWith(b.sequence, sequence));
  return { exact, prefix };
}

/**
 * Pares de atalhos que brigam: no mesmo escopo, a mesma sequência ou uma que é começo da outra
 * (`g` sozinho nunca deixaria `g h` acontecer). Um escopo interno que repete uma tecla do global é
 * de propósito: com o foco ali, ele tem a vez.
 */
export function findConflicts(bindings: readonly Binding[]): Array<[Binding, Binding]> {
  const out: Array<[Binding, Binding]> = [];
  bindings.forEach((a, i) => {
    for (const b of bindings.slice(i + 1)) {
      if (a.action === b.action || a.scope !== b.scope) continue;
      if (startsWith(a.sequence, b.sequence) || startsWith(b.sequence, a.sequence)) out.push([a, b]);
    }
  });
  return out;
}

/** Confere o keymap salvo: só listas de atalhos em texto, normalizados. */
export function readKeymap(value: unknown): Keymap {
  if (!value || typeof value !== "object" || Array.isArray(value)) return {};
  const out: Keymap = {};
  for (const [id, keys] of Object.entries(value)) {
    if (!Array.isArray(keys) || id.length > (id.startsWith("plugin.") ? 104 : 80)) continue;
    const list = keys
      .filter((key): key is string => typeof key === "string" && key.trim().length > 0 && key.length <= 40)
      .map((key) => parseBinding(key).join(" "));
    out[id] = [...new Set(list)].slice(0, 4);
  }
  return out;
}

export const isApple = () => typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);
