import { test } from "node:test";
import assert from "node:assert/strict";
import { PassThrough } from "node:stream";
import { run, type Plugin } from "../av-plugin-sdk.ts";

async function session(plugin: Plugin, lines: unknown[]) {
  const input = new PassThrough();
  const out: string[] = [];
  let exited = false;
  const done = run(plugin, { input, write: (l) => out.push(l), exit: () => { exited = true; } });
  for (const l of lines) input.write((typeof l === "string" ? l : JSON.stringify(l)) + "\n");
  await new Promise((r) => setTimeout(r, 50));
  input.end();
  await done;
  return { out: out.map((l) => JSON.parse(l)), exited };
}

test("resultado que não vira JSON responde com erro sem derrubar", async () => {
  const { out } = await session({ tools: () => ({ tools: [{ n: 1n }] }) as never }, [
    { jsonrpc: "2.0", id: 1, method: "tools/list" },
  ]);
  assert.equal(out[0].id, 1);
  assert.ok(out[0].error);
});

test("linha JSON que não é objeto é ignorada", async () => {
  const { out } = await session({ tools: () => ({ tools: [] }) }, ["null", "[1]", { jsonrpc: "2.0", id: 2, method: "tools/list" }]);
  assert.deepEqual(out.map((m) => m.id), [2]);
});

test("throw síncrono em configChanged e shutdown não derruba e shutdown responde", async () => {
  const { out, exited } = await session({
    configChanged: () => { throw new Error("x"); },
    shutdown: () => { throw new Error("y"); },
  }, [{ jsonrpc: "2.0", method: "config_changed", params: { config: { a: 1 } } }, { jsonrpc: "2.0", id: 3, method: "shutdown" }]);
  assert.equal(out.at(-1).id, 3);
  assert.equal(out.at(-1).result, null);
  assert.ok(exited);
});

test("work_items recebe a config do projeto", async () => {
  const { out } = await session({ listWorkItems: (_c, project) => [{ id: "1", title: String(project.config?.board) }] as never }, [
    { jsonrpc: "2.0", id: 4, method: "work_items/list", params: { project: { id: "p" }, config: { board: "b" }, query: null } },
  ]);
  assert.equal(out[0].result.items[0].title, "b");
});
