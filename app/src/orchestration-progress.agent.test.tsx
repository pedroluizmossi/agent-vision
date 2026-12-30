import { fireEvent, render, screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { PlanState } from "@/api";
import i18n from "@/lib/i18n";
import { SegmentedProgress } from "@/components/orchestration/SegmentedProgress";

const plan = {
  items: [{ id: "a", kind: "task", title: "Tela", status: "accepted" }, { id: "b", kind: "task", title: "Rota", status: "open" }],
  tasks: [],
} as unknown as PlanState;

test("o andamento do plano não esconde os botões das tarefas dentro da barra", async () => {
  await i18n.changeLanguage("pt-BR");
  const onSelect = vi.fn();
  render(<SegmentedProgress plan={plan} selectedId="a" onSelect={onSelect} />);
  const bar = screen.getByRole("progressbar", { name: "Tarefas aceitas" });
  expect([bar.getAttribute("aria-valuenow"), bar.getAttribute("aria-valuemax")]).toEqual(["1", "2"]);
  expect(within(bar).queryByRole("button")).toBeNull();
  const items = within(screen.getByRole("group", { name: "Tarefas do plano" })).getAllByRole("button");
  expect(items.map((item) => item.getAttribute("aria-pressed"))).toEqual(["true", "false"]);
  fireEvent.click(items[1]!);
  expect(onSelect).toHaveBeenCalledWith("b");
});
