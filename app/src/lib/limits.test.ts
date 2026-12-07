import { expect, test } from "vitest";
import type { AgentLimits } from "@/api";
import { limitAlert } from "./limits";

const blocked = (account: string | null): AgentLimits =>
  ({ agent: "claude_code", account, limits: [{ window: "five_hour", used_percent: 100, resets_at: null, status: "rejected" }] }) as unknown as AgentLimits;
const free = (account: string | null): AgentLimits =>
  ({ agent: "claude_code", account, limits: [{ window: "five_hour", used_percent: 10, resets_at: null, status: "allowed" }] }) as unknown as AgentLimits;

// Os limites são por conta: o aviso do Delegar vale para a conta escolhida, não para a primeira da lista.
test("aviso de limite da conta escolhida", () => {
  const now = Date.now();
  const all = [free(null), blocked("trabalho")];
  expect(limitAlert(all, "claude_code", 80, now)).toBeNull();
  expect(limitAlert(all, "claude_code", 80, now, "trabalho")?.level).toBe("blocked");
});
