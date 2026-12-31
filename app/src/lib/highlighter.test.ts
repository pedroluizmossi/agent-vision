import { expect, test, vi } from "vitest";

const create = vi.hoisted(() => vi.fn());
vi.mock("shiki/core", () => ({ createHighlighterCore: create }));

import { loadHighlighter } from "@/lib/highlighter";

test("uma falha ao carregar o destaque não vale para sempre", async () => {
  create.mockRejectedValueOnce(new Error("sem rede"));
  create.mockResolvedValue({ getLoadedLanguages: () => ["json"] });
  await expect(loadHighlighter("json")).rejects.toThrow("sem rede");
  expect(await loadHighlighter("json")).toMatchObject({ highlight: expect.any(Function) });
  await loadHighlighter("json");
  expect(create).toHaveBeenCalledTimes(2);
});
