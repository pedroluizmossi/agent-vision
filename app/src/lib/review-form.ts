import type { ReviewFinding, ReviewForm } from "@/bindings/core";
import { daemonTool } from "./mcp-apps";

const SEVERITIES = ["high", "medium", "low"] as const;

const text = (value: unknown) => (typeof value === "string" && value.trim() ? value.trim() : null);

/**
 * A ficha que o revisor registrou com `finish_review`, lida dos argumentos da chamada. O daemon já a conferiu: aqui só se lê, e o que
 * não tem a forma esperada fica de fora. `null`: a chamada é de outra ferramenta.
 */
export function reviewFormOf(name: string, input: unknown): ReviewForm | null {
  if (daemonTool(name, input) !== "finish_review" || !input || typeof input !== "object") return null;
  const outer = input as Record<string, unknown>;
  // No Oh My Pi a chamada vem por `av_call`, com os argumentos dentro.
  let args = outer;
  if (name === "av_call") {
    const inner = parsed(outer.arguments ?? outer.args);
    if (!inner || typeof inner !== "object") return null;
    args = inner as Record<string, unknown>;
  }
  if (typeof args.approved !== "boolean") return null;
  const list = parsed(args.findings);
  const findings = (Array.isArray(list) ? list : []).flatMap((item): ReviewFinding[] => {
    const row = item && typeof item === "object" ? (item as Record<string, unknown>) : {};
    const severity = SEVERITIES.find((s) => s === row.severity);
    const problem = text(row.problem);
    return severity && problem
      ? [{ severity, problem, file: text(row.file), line: typeof row.line === "number" ? row.line : null, fix: text(row.fix) }]
      : [];
  });
  findings.sort((a, b) => SEVERITIES.indexOf(a.severity) - SEVERITIES.indexOf(b.severity));
  const checked = (Array.isArray(args.checked) ? args.checked : []).flatMap((item) => text(item) ?? []);
  return { approved: args.approved, findings, checked };
}

function parsed(value: unknown): unknown {
  if (typeof value !== "string") return value;
  try {
    return JSON.parse(value);
  } catch {
    return undefined;
  }
}
