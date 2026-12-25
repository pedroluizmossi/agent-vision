import fs from "node:fs";
import path from "node:path";
import { expect, it } from "vitest";
import { z } from "zod";
import { catalog } from "@/components/json-render/catalog";

// O daemon confere os painéis pelo mesmo catálogo (`crates/core/src/panels.rs`), tirado daqui.
const FILE = path.resolve(import.meta.dirname, "../../crates/core/src/panels/catalog.json");

it("o catálogo do daemon está em dia; para regerar: UPDATE_PANEL_CATALOG=1 pnpm vitest run src/json-render-catalog.test.ts", () => {
  const { components, actions } = catalog.data as unknown as {
    components: Record<string, { props: z.ZodType; slots?: string[]; events?: string[] }>;
    actions: Record<string, { params?: z.ZodType }>;
  };
  const schema = (type: z.ZodType) => {
    const { $schema: _, ...rest } = z.toJSONSchema(type, { io: "input" });
    return rest;
  };
  const made = `${JSON.stringify({
    components: Object.fromEntries(Object.entries(components).map(([name, c]) => [name, { props: schema(c.props), children: !!c.slots?.length, events: c.events ?? [] }])),
    actions: Object.fromEntries(Object.entries(actions).map(([name, a]) => [name, a.params ? schema(a.params) : {}])),
  }, null, 1)}\n`;
  if (process.env.UPDATE_PANEL_CATALOG) {
    fs.mkdirSync(path.dirname(FILE), { recursive: true });
    fs.writeFileSync(FILE, made);
  }
  expect(fs.readFileSync(FILE, "utf8").replaceAll("\r\n", "\n")).toBe(made);
});
