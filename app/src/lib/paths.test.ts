import { expect, test } from "vitest";
import { folderHints } from "./paths";

test("nomes de arquivo repetidos ganham só o pedaço da pasta que os separa", () => {
  const hints = folderHints(["src/a/index.ts", "src/b/index.ts", "src/main.ts", "index.ts"]);
  expect(Object.fromEntries(hints)).toEqual({ "src/a/index.ts": "a", "src/b/index.ts": "b" });
  expect(folderHints(["app/x/ui/a.ts", "lib/x/ui/a.ts"]).get("lib/x/ui/a.ts")).toBe("lib/x/ui");
  expect(folderHints(["C:\\outro\\a.ts", "src/a.ts"]).get("C:\\outro\\a.ts")).toBe("outro");
});
