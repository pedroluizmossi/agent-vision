import { expect, test } from "vitest";
import { AUTONOMIES, nextMode } from "@/lib/autonomy";

test("são dois níveis e o atalho alterna entre eles", () => {
  expect(AUTONOMIES).toEqual(["read_only", "full"]);
  expect(nextMode("full")).toBe("read_only");
  expect(nextMode("read_only")).toBe("full");
});
