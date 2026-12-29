// Regras do assistente de configuração (`components/setup/`) e do cartão Primeiros passos. O estado do
// assistente é preferência de interface (`av.setup` no localStorage); o resto vem do daemon.
import { useSyncExternalStore } from "react";
import type { AccountLogin, AgentInfo, AgentKind, AgentLogin } from "@/api";
import { isWindowsPath } from "@/lib/paths";

export const SETUP_STEPS = ["preferences", "agents", "project", "defaults", "links", "task"] as const;
export type SetupStep = (typeof SETUP_STEPS)[number];

/** Idioma, tema e avisos são preferências do app: o único passo que funciona sem o daemon. */
export const needsDaemon = (step: SetupStep) => step !== "preferences";

export const isSetupStep = (value: unknown): value is SetupStep => SETUP_STEPS.some((step) => step === value);

export type SetupState = {
  /** `new`: nunca concluído nem dispensado; só assim ele abre sozinho na primeira abertura. */
  status: "new" | "done" | "dismissed";
  /** Passos pulados (sai da lista quem depois é feito pelo Continuar). */
  skipped: SetupStep[];
  /** Passos confirmados pelo Continuar. */
  confirmed: SetupStep[];
  /** O cartão Primeiros passos foi escondido. */
  cardHidden: boolean;
};

const KEY = "av.setup";
/** A pasta `docs/` no GitHub: os links de ajuda do app apontam para lá. */
export const DOCS_URL = "https://github.com/pedroluizmossi/agent-vision/blob/master/docs";
export const SETUP_DEFAULT: SetupState = { status: "new", skipped: [], confirmed: [], cardHidden: false };

const steps = (value: unknown): SetupStep[] => (Array.isArray(value) ? SETUP_STEPS.filter((step) => value.includes(step)) : []);

export function parseSetupState(raw: string | null): SetupState {
  try {
    const saved = JSON.parse(raw ?? "null");
    if (!saved || typeof saved !== "object" || Array.isArray(saved)) return SETUP_DEFAULT;
    return {
      status: saved.status === "done" || saved.status === "dismissed" ? saved.status : "new",
      skipped: steps(saved.skipped),
      confirmed: steps(saved.confirmed),
      cardHidden: saved.cardHidden === true,
    };
  } catch {
    return SETUP_DEFAULT;
  }
}

// A leitura acompanha o texto guardado: limpar o armazenamento (os testes fazem isso) volta ao padrão.
let cache: { raw: string | null; state: SetupState } | null = null;
const listeners = new Set<() => void>();

function read(): string | null {
  try {
    return localStorage.getItem(KEY);
  } catch {
    return null;
  }
}

export function getSetupState(): SetupState {
  const raw = read();
  if (cache?.raw !== raw) cache = { raw, state: parseSetupState(raw) };
  return cache.state;
}

export function updateSetupState(change: (state: SetupState) => SetupState) {
  const current = getSetupState();
  const next = change(current);
  if (next === current) return;
  const raw = JSON.stringify(next);
  try {
    localStorage.setItem(KEY, raw);
  } catch {
    // Armazenamento indisponível (janela privada): segue só em memória.
  }
  cache = { raw: read() ?? raw, state: next };
  listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export function useSetupState(): SetupState {
  return useSyncExternalStore(subscribe, getSetupState, getSetupState);
}

/** Continuar (`done`) ou Pular (`skipped`) um passo. */
export function markStep(state: SetupState, step: SetupStep, how: "done" | "skipped"): SetupState {
  const without = (list: SetupStep[]) => list.filter((s) => s !== step);
  return how === "done"
    ? { ...state, skipped: without(state.skipped), confirmed: [...without(state.confirmed), step] }
    : { ...state, skipped: [...without(state.skipped), step], confirmed: without(state.confirmed) };
}

/** O assistente abre sozinho só na primeira abertura: nada cadastrado, nada delegado e nunca fechado. */
export const opensAlone = (state: SetupState, projects: number, tasks: number) =>
  state.status === "new" && projects === 0 && tasks === 0;

/**
 * Sem daemon não dá para saber se há projetos; o sinal é o `av.setup` nunca concluído nem fechado. Quem já
 * usa o app e só está com o daemon parado tem o estado `done` ou `dismissed` e não vê o assistente.
 */
export const opensOffline = (state: SetupState, offline: boolean) => state.status === "new" && offline;

export type PendingKey = "cli" | "project" | "defaults" | "link" | "import" | "task";

export interface PendingItem {
  key: PendingKey;
  /** O passo do assistente que resolve. */
  step: SetupStep;
  done: boolean;
  optional: boolean;
}

/**
 * O que o cartão Primeiros passos lista. `linked` e `connections` são `undefined` enquanto o daemon não
 * respondeu: a linha fica de fora em vez de aparecer pendente por engano.
 */
export function pendingItems({ agents, projects, tasks, linked, connections, state }: {
  agents: AgentInfo[];
  projects: number;
  tasks: number;
  linked: boolean | undefined;
  connections: number | undefined;
  state: SetupState;
}): PendingItem[] {
  const items: PendingItem[] = [
    { key: "cli", step: "agents", done: agents.some((a) => a.available), optional: false },
    { key: "project", step: "project", done: projects > 0, optional: false },
    { key: "defaults", step: "defaults", done: state.confirmed.includes("defaults") || state.status === "new", optional: false },
  ];
  if (linked !== undefined) items.push({ key: "link", step: "links", done: linked, optional: true });
  // Importar é opcional: só fica pendente para quem pulou o passo e não tem nenhuma conexão.
  if (connections !== undefined) {
    items.push({ key: "import", step: "links", done: connections > 0 || !state.skipped.includes("links"), optional: true });
  }
  items.push({ key: "task", step: "task", done: tasks > 0, optional: false });
  return items;
}

/** Comando de instalação de cada CLI, como em `docs/comecar/instalacao.md`; sem um, só o link da doc. */
export const INSTALL_COMMANDS: Partial<Record<AgentKind, string>> = {
  claude_code: "npm install -g @anthropic-ai/claude-code",
  codex: "npm install -g @openai/codex",
};

/** Como entrar em cada CLI, como em `docs/comecar/instalacao.md`. */
export const LOGIN_COMMANDS: Record<AgentKind, string> = {
  claude_code: "claude auth login",
  codex: "codex login",
  omp: "omp login",
  agy: "agy login",
};

/** O login de uma conta do Claude Code que não é a do daemon vai com a pasta dela (`CLAUDE_CONFIG_DIR`); no Windows, para o PowerShell. */
export function loginCommand(kind: AgentKind, accountPath?: string | null): string {
  const command = LOGIN_COMMANDS[kind];
  if (kind !== "claude_code" || !accountPath) return command;
  if (isWindowsPath(accountPath)) return `$env:CLAUDE_CONFIG_DIR='${accountPath.replace(/'/g, "''")}'; ${command}`;
  const dir = /^[\w@%+=:,./-]+$/.test(accountPath) ? accountPath : `'${accountPath.replace(/'/g, `'\\''`)}'`;
  return `CLAUDE_CONFIG_DIR=${dir} ${command}`;
}

export const INSTALL_DOCS_URL = `${DOCS_URL}/comecar/instalacao.md#clis-dos-agents`;

/** A linha de login que vale para uma conta: a do Claude Code escolhida, ou a principal (a primeira). */
export function accountLogin(login: AgentLogin | undefined, account: string | null): AccountLogin | undefined {
  if (!login?.supported) return undefined;
  return (account ? login.accounts.find((row) => row.account === account) : undefined) ?? login.accounts[0];
}

/**
 * O agent está sem login certo naquela conta. `unknown`, CLI sem comando de status (Oh My Pi) e login
 * ainda não conferido não contam: o aviso só aparece quando a CLI disse que não há login.
 */
export const loggedOut = (login: AgentLogin | undefined, account: string | null) =>
  accountLogin(login, account)?.state === "logged_out";

/**
 * O agent padrão a sugerir quando o atual não serve: sem CLI, ou com a CLI dizendo que não há login. Fica
 * o primeiro com login confirmado; sem nenhum, o primeiro com CLI. `null`: o atual serve, ou não há o que
 * sugerir.
 */
export function preferredAgent(
  agents: readonly AgentInfo[],
  logins: Partial<Record<AgentKind, AgentLogin>>,
  current: AgentKind,
  account: string | null,
): AgentKind | null {
  const available = agents.filter((a) => a.available);
  const accountOf = (kind: AgentKind) => (kind === "claude_code" ? account : null);
  const usable = available.some((a) => a.kind === current);
  if (usable && !loggedOut(logins[current], accountOf(current))) return null;
  const logged = available.find((a) => a.kind !== current && accountLogin(logins[a.kind], accountOf(a.kind))?.state === "logged_in");
  if (logged) return logged.kind;
  return usable ? null : available[0]?.kind ?? null;
}

/**
 * Onde o daemon deveria estar, para o assistente dizer o que fazer quando ele não responde: no app desktop
 * (Linux ou Windows) ele sobe embutido; no navegador, alguém o sobe por fora.
 */
export type DaemonSetup = "desktop" | "browser";

export function daemonSetup(desktop: boolean): DaemonSetup {
  return desktop ? "desktop" : "browser";
}

export const DAEMON_DOCS_URL: Record<DaemonSetup, string> = {
  desktop: `${DOCS_URL}/comecar/daemon-e-app.md#daemon-embutido-no-app`,
  browser: `${DOCS_URL}/comecar/daemon-e-app.md#só-a-ui-no-navegador`,
};

/** Pedidos prontos do último passo: só leitura, para a primeira tarefa não mexer em nada. */
export const STARTER_PROMPTS = ["architecture", "tests", "risks"] as const;
export type StarterPrompt = (typeof STARTER_PROMPTS)[number];
