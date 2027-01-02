import { expect, test } from "vitest";
import { splitData } from "./workflow-data";

test("os dados de um passo ficam à parte, menos um valor curto", () => {
  expect(splitData('Valide o PR #<data>446</data> agora.\n\n<data>[{"id":"b1"}]</data>\n\nSó isso.')).toEqual([
    { data: false, text: "Valide o PR #446 agora.\n\n" }, { data: true, text: '[{"id":"b1"}]' }, { data: false, text: "\n\nSó isso." },
  ]);
  expect(splitData("sem <data>fim")).toEqual([{ data: false, text: "sem <data>fim" }]);
});
