import type { AgentKind, AgentLimits, UsageLimit } from "@/api";

export type LimitLevel = "ok" | "warning" | "blocked";

/** Uma janela de limite pronta para mostrar. */
export interface LimitView {
  window: string;
  /** Uso de 0 a 100; `null` quando a CLI não informou. */
  percent: number | null;
  resetsAt: string | null;
  level: LimitLevel;
  /** O horário do reset já passou: a janela recomeçou desde a última leitura. */
  renewed: boolean;
}

/** Troca (ou acrescenta) a entrada do mesmo agent e conta, mantendo a ordem do daemon. */
export function upsertLimits(list: AgentLimits[], entry: AgentLimits): AgentLimits[] {
  const same = (l: AgentLimits) => l.agent === entry.agent && (l.account ?? null) === (entry.account ?? null);
  return list.some(same) ? list.map((l) => (same(l) ? entry : l)) : [...list, entry];
}

/**
 * Nome da conta para mostrar (o apelido das Configurações, ou o nome da pasta): só quando o mesmo
 * agent tem mais de uma.
 */
export function accountLabel(all: AgentLimits[], entry: AgentLimits, labels: ReadonlyMap<string, string> = new Map()): string | null {
  if (!entry.account) return null;
  if (all.filter((l) => l.agent === entry.agent).length < 2) return null;
  return labels.get(entry.account) ?? entry.account;
}

const LEVEL_ORDER: Record<LimitLevel, number> = { ok: 0, warning: 1, blocked: 2 };

/**
 * Situação de uma janela. `warnPercent` 0 desliga o aviso por porcentagem (e o aviso da própria
 * CLI); o bloqueio sempre aparece. Depois do reset, a janela volta a zero.
 */
export function limitView(limit: UsageLimit, warnPercent: number, now: number): LimitView {
  const reset = limit.resets_at ? Date.parse(limit.resets_at) : Number.NaN;
  if (Number.isFinite(reset) && reset <= now) {
    return { window: limit.window, percent: 0, resetsAt: null, level: "ok", renewed: true };
  }
  const percent = limit.used_percent == null ? null : Math.round(Math.min(100, Math.max(0, limit.used_percent)));
  const level: LimitLevel =
    // Compara o valor sem arredondar: 99,6% ainda deixa usar.
    limit.status === "rejected" || (limit.used_percent ?? 0) >= 100 ? "blocked"
    : warnPercent > 0 && (limit.status === "warning" || (percent != null && percent >= warnPercent)) ? "warning"
    : "ok";
  return { window: limit.window, percent, resetsAt: limit.resets_at, level, renewed: false };
}

/** A janela mais crítica de um agent, na conta escolhida (`null`: a principal), se alguma pede aviso. */
export function limitAlert(
  all: AgentLimits[] | undefined,
  agent: AgentKind,
  warnPercent: number,
  now: number,
  account: string | null = null,
): LimitView | null {
  // Os limites são por conta: a primeira do agent pode não ser a do envio.
  const entry = all?.find((l) => l.agent === agent && (l.account ?? null) === (account || null));
  if (!entry) return null;
  let worst: LimitView | null = null;
  for (const limit of entry.limits) {
    const view = limitView(limit, warnPercent, now);
    if (view.level === "ok") continue;
    const diff = worst ? LEVEL_ORDER[view.level] - LEVEL_ORDER[worst.level] : 1;
    if (diff > 0 || (diff === 0 && (view.percent ?? 0) > (worst?.percent ?? 0))) worst = view;
  }
  return worst;
}
