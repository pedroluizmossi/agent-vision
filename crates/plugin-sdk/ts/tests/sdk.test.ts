import { test } from "node:test";
import assert from "node:assert/strict";
import { PassThrough } from "node:stream";
import { run, tool, type Plugin } from "../av-plugin-sdk.ts";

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

test("U+2028 no texto não parte a mensagem, nem um caractere cortado entre dois pedaços", async () => {
  const input = new PassThrough();
  const out: string[] = [];
  const done = run({ callTool: (_c, _n, args) => ({ content: [{ type: "text", text: String(args.t) }] }) }, { input, write: (l) => out.push(l), exit: () => {} });
  const line = Buffer.from(JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "x", arguments: { t: "a\u2028b\u2029ção" } } }) + "\n");
  const middle = line.indexOf("ç") + 1;
  input.write(line.subarray(0, middle));
  await new Promise((r) => setTimeout(r, 10));
  // A última linha pode vir sem quebra no fim.
  input.end(Buffer.concat([line.subarray(middle), Buffer.from('{"jsonrpc":"2.0","id":2,"method":"tools/list"}')]));
  await done;
  await new Promise((r) => setTimeout(r, 10));
  assert.deepEqual(out.map((l) => JSON.parse(l).id).sort(), [1, 2]);
  assert.equal(out.map((l) => JSON.parse(l)).find((m) => m.id === 1).result.content[0].text, "a\u2028b\u2029ção");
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

test("protocol nulo não derruba o initialize e o 1.1 volta como veio", async () => {
  const offered = { version: "1.1", capabilities: [] };
  const { out } = await session({}, [
    { jsonrpc: "2.0", id: 1, method: "initialize", params: { api: 1, protocol: null } },
    { jsonrpc: "2.0", id: 2, method: "initialize", params: { api: 1, protocol: offered } },
  ]);
  const result = (id: number) => out.find((m) => m.id === id).result;
  assert.deepEqual(result(1), {});
  assert.deepEqual(result(2), { protocol: offered });
});

test("work_items recebe a config do projeto", async () => {
  const { out } = await session({ listWorkItems: (_c, project) => [{ id: "1", title: String(project.config?.board) }] as never }, [
    { jsonrpc: "2.0", id: 4, method: "work_items/list", params: { project: { id: "p" }, config: { board: "b" }, query: null } },
  ]);
  assert.equal(out[0].result.items[0].title, "b");
});

test("pedido que não vira JSON falha na hora e não deixa o prazo correndo", async () => {
  const timers = () => process.getActiveResourcesInfo().filter((name) => name === "Timeout").length;
  let left = -1;
  const { out } = await session({
    callTool: async (ctx) => {
      await new Promise((done) => setImmediate(done));
      const before = timers();
      const why = await ctx.post("/api/x", { n: 1n }).catch((e: unknown) => String(e));
      left = timers() - before;
      return { content: [{ type: "text", text: String(why) }] };
    },
  }, [{ jsonrpc: "2.0", id: 5, method: "tools/call", params: { name: "x" } }]);
  assert.match(out[0].result.content[0].text, /BigInt/);
  assert.equal(left, 0);
});

test("a ferramenta diz se só consulta", () => {
  assert.deepEqual(tool("a", "b", {}), { name: "a", description: "b", inputSchema: {} });
  assert.deepEqual(tool("a", "b", {}, false).annotations, { readOnlyHint: false });
});
