import { expect, test } from "vitest";
import type { PlanState } from "@/api";
import { describeTimelineEntry } from "@/components/orchestration/PlanTimelineRail";
import i18n from "@/lib/i18n";
import { planTimeline } from "@/lib/orchestration";

test("etapa de fechamento e troca de perfil saem em texto, com o nome no lugar do id", async () => {
  await i18n.changeLanguage("pt-BR");
  const at = "2026-12-20T12:00:00Z";
  const describe = (action: string, value: string) => {
    const plan = {
      items: [], tasks: [], history: [{ at, detail: { action, value } }], profile: { id: "p-1", name: "Rigoroso" },
      finish_runs: [{ stage_id: "e-1", label: "Abrir PR", status: "running" }],
    } as unknown as PlanState;
    return describeTimelineEntry(plan, planTimeline(plan)[0]!, i18n.t);
  };
  expect(describe("run_stage", "e-1")).toBe("Etapa de fechamento iniciada · Abrir PR");
  expect(describe("skip_stage", "sumiu")).toBe("Etapa de fechamento pulada");
  expect(describe("profile", "p-1")).toBe("Perfil de orquestração trocado · Rigoroso");
  // O perfil já foi trocado de novo: sem o nome dele, só a ação.
  expect(describe("profile", "p-0")).toBe("Perfil de orquestração trocado");
  expect(describe("redirect", "foque no login")).toBe("Orientação enviada · foque no login");
  await i18n.changeLanguage("en");
});
