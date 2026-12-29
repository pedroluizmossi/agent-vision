import { afterEach, beforeEach, expect, test } from "vitest";
import type { AgentInfo, AgentLogin } from "@/api";
import {
  SETUP_DEFAULT,
  daemonSetup,
  getSetupState,
  loggedOut,
  loginCommand,
  markStep,
  needsDaemon,
  opensAlone,
  opensOffline,
  parseSetupState,
  pendingItems,
  preferredAgent,
  updateSetupState,
} from "@/lib/setup-wizard";

beforeEach(() => localStorage.removeItem("av.setup"));
afterEach(() => localStorage.clear());

const codex: AgentInfo = { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true };
const claude: AgentInfo = { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true };
const omp: AgentInfo = { kind: "omp", label: "Oh My Pi", binary: "omp", path: "/bin/omp", available: true };

test("estado guardado inválido volta ao padrão, campo a campo", () => {
  expect(parseSetupState(null)).toEqual(SETUP_DEFAULT);
  expect(parseSetupState("{")).toEqual(SETUP_DEFAULT);
  expect(parseSetupState(JSON.stringify({ status: "x", skipped: ["links", "outro"], confirmed: "agents", cardHidden: 1 })))
    .toEqual({ status: "new", skipped: ["links"], confirmed: [], cardHidden: false });
});

test("o estado acompanha o armazenamento e limpar volta ao começo", () => {
  updateSetupState((s) => ({ ...s, status: "done" }));
  expect(getSetupState().status).toBe("done");
  localStorage.clear();
  expect(getSetupState()).toEqual(SETUP_DEFAULT);
});

test("continuar tira o passo dos pulados, e pular tira dos feitos", () => {
  const skipped = markStep(SETUP_DEFAULT, "links", "skipped");
  expect(skipped).toMatchObject({ skipped: ["links"], confirmed: [] });
  expect(markStep(skipped, "links", "done")).toMatchObject({ skipped: [], confirmed: ["links"] });
});

test("abre sozinho só na primeira abertura", () => {
  expect(opensAlone(SETUP_DEFAULT, 0, 0)).toBe(true);
  expect(opensAlone(SETUP_DEFAULT, 1, 0)).toBe(false);
  expect(opensAlone(SETUP_DEFAULT, 0, 3)).toBe(false);
  expect(opensAlone({ ...SETUP_DEFAULT, status: "dismissed" }, 0, 0)).toBe(false);
});

test("pendências: opcionais só com a resposta do daemon, e importar só para quem pulou o passo", () => {
  const base = { agents: [codex], projects: 1, tasks: 0, state: { ...SETUP_DEFAULT, status: "done" as const } };
  const keys = (items: ReturnType<typeof pendingItems>) => items.filter((i) => !i.done).map((i) => i.key);
  expect(keys(pendingItems({ ...base, linked: undefined, connections: undefined }))).toEqual(["defaults", "task"]);
  expect(keys(pendingItems({ ...base, linked: false, connections: 0 }))).toEqual(["defaults", "link", "task"]);
  const skipped = { ...base.state, skipped: ["links" as const], confirmed: ["defaults" as const] };
  expect(keys(pendingItems({ ...base, state: skipped, linked: true, connections: 0 }))).toEqual(["import", "task"]);
  expect(keys(pendingItems({ ...base, state: skipped, linked: true, connections: 2 }))).toEqual(["task"]);
});

test("com o daemon fora do ar, abre sozinho só quem nunca concluiu nem fechou o assistente", () => {
  expect(opensOffline(SETUP_DEFAULT, true)).toBe(true);
  expect(opensOffline(SETUP_DEFAULT, false)).toBe(false);
  expect(opensOffline({ ...SETUP_DEFAULT, status: "done" }, true)).toBe(false);
  expect(opensOffline({ ...SETUP_DEFAULT, status: "dismissed" }, true)).toBe(false);
  expect(needsDaemon("preferences")).toBe(false);
  expect(needsDaemon("agents")).toBe(true);
});

test("o caso do daemon sai do shell, igual no Linux e no Windows", () => {
  expect(daemonSetup(false)).toBe("browser");
  expect(daemonSetup(true)).toBe("desktop");
});

const login = (kind: AgentLogin["kind"], ...rows: AgentLogin["accounts"]): AgentLogin => ({ kind, supported: true, accounts: rows });

test("sem login só quando a CLI disse isso, na conta que a tarefa usa", () => {
  const claudeLogin = login("claude_code",
    { account: "claude", state: "logged_in", method: "subscription" },
    { account: "claude-work", state: "logged_out" });
  expect(loggedOut(claudeLogin, null)).toBe(false);
  expect(loggedOut(claudeLogin, "claude-work")).toBe(true);
  // Conta que sumiu: vale a principal.
  expect(loggedOut(claudeLogin, "outra")).toBe(false);
  expect(loggedOut(login("codex", { state: "unknown", error: "prazo" }), null)).toBe(false);
  expect(loggedOut({ kind: "omp", supported: false, accounts: [] }, null)).toBe(false);
  expect(loggedOut(undefined, null)).toBe(false);
});

test("o agent padrão sugerido troca só um agent sem CLI ou sem login por um com login", () => {
  const logins = {
    claude_code: login("claude_code", { account: "claude", state: "logged_out" }),
    codex: login("codex", { state: "logged_in", method: "api_key" }),
    omp: { kind: "omp" as const, supported: false, accounts: [] },
  };
  expect(preferredAgent([claude, codex, omp], logins, "claude_code", null)).toBe("codex");
  expect(preferredAgent([claude, codex, omp], logins, "codex", null)).toBeNull();
  // Oh My Pi não confere login: fica.
  expect(preferredAgent([claude, codex, omp], logins, "omp", null)).toBeNull();
  // Nenhum com login: o atual sem login fica; sem CLI, vai o primeiro que tem.
  expect(preferredAgent([claude], { claude_code: logins.claude_code }, "claude_code", null)).toBeNull();
  expect(preferredAgent([codex], {}, "claude_code", null)).toBe("codex");
});

test("o login de outra conta do Claude Code vai com a pasta dela", () => {
  expect(loginCommand("claude_code")).toBe("claude auth login");
  expect(loginCommand("claude_code", "/home/ana/.claude-work")).toBe("CLAUDE_CONFIG_DIR=/home/ana/.claude-work claude auth login");
  expect(loginCommand("codex", "/x")).toBe("codex login");
  expect(loginCommand("claude_code", "/home/ana/minha pasta/.claude")).toBe("CLAUDE_CONFIG_DIR='/home/ana/minha pasta/.claude' claude auth login");
  // No Windows, a forma do PowerShell.
  expect(loginCommand("claude_code", String.raw`C:\Users\d'avila\.claude-work`)).toBe(String.raw`$env:CLAUDE_CONFIG_DIR='C:\Users\d''avila\.claude-work'; claude auth login`);
});
