import { expect, test } from "vitest";
import { costText, estimateCost, isApprox, rowCost, shownCost, taskCost } from "@/lib/cost";
import { money } from "@/lib/format";

test("com o equivalente em API, o custo soma gasto e assinatura", () => {
  expect(shownCost({ spent: 1, api: 2 }, "equivalent")).toBe(3);
  expect(shownCost({ spent: null, api: 2 }, "equivalent")).toBe(2);
  expect(shownCost({ spent: null, api: null }, "equivalent")).toBeNull();
  expect(taskCost({ cost_usd: 0.5, api_equivalent_usd: undefined }, "equivalent")).toBe(0.5);
  expect(rowCost({ cost_usd: 1, api_equivalent_usd: 4 }, "equivalent")).toBe(5);
});

test("com só o gasto real, o equivalente em API fica de fora", () => {
  expect(shownCost({ spent: 1, api: 2 }, "spent")).toBe(1);
  expect(shownCost({ spent: null, api: 2 }, "spent")).toBeNull();
  expect(rowCost({ cost_usd: 1, api_equivalent_usd: 4 }, "spent")).toBe(1);
});

test("o valor leva ~ quando tem equivalente em API ou foi estimado", () => {
  expect(isApprox({ spent: 1, api: 2 }, "equivalent")).toBe(true);
  expect(isApprox({ spent: 1, api: 2 }, "spent")).toBe(false);
  expect(isApprox({ spent: 1, api: 0, estimated: true }, "spent")).toBe(true);
  expect(costText({ spent: 1, api: 2 }, "equivalent")).toBe(`~${money(3)}`);
  expect(costText({ spent: 1, api: 2 }, "spent")).toBe(money(1));
  expect(costText({ spent: null, api: null }, "equivalent")).toBeNull();
});

test("a estimativa usa o consumo e cai para o gasto quando o daemon não manda", () => {
  const base = { basis: "agent", samples: 5, cost_p50: 1, cost_p90: 2, duration_p50_s: null, duration_p90_s: null, success_rate: null } as const;
  expect(estimateCost({ ...base, consumed_p50: 3, consumed_p90: 4 }, "equivalent")).toEqual({ p50: 3, p90: 4 });
  expect(estimateCost({ ...base, consumed_p50: 3, consumed_p90: 4 }, "spent")).toEqual({ p50: 1, p90: 2 });
  expect(estimateCost({ ...base, consumed_p50: null, consumed_p90: null }, "equivalent")).toEqual({ p50: 1, p90: 2 });
});
