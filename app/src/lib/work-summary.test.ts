import type { UIMessage } from "@tanstack/ai";
import { expect, test } from "vitest";
import type { TaskEvent } from "@/api";
import { transcriptMessages } from "./transcript";
import { changePath, conversationChanges, conversationEdits, fileChanges, inputFiles, workCounts, workKind } from "./work-summary";

test("o arquivo mudado aparece relativo à pasta conhecida mais funda; fora dela, inteiro", () => {
  const roots = ["/home/dev/.wt/abc", "/home/dev/repo", "/home/dev/repo"];
  expect(changePath("/home/dev/.wt/abc/src/a.ts", roots)).toBe("src/a.ts");
  expect(changePath("/home/dev/repo/README.md", roots)).toBe("README.md");
  expect(changePath("/home/dev/repository/x.ts", roots)).toBe("/home/dev/repository/x.ts");
  expect(changePath("/etc/hosts", [null, undefined])).toBe("/etc/hosts");
  // O caminho relativo que a CLI mandou fica como veio, sem `./`.
  expect(changePath("./src/b.ts", roots)).toBe("src/b.ts");
  expect(changePath("src\\b.ts", roots)).toBe("src\\b.ts");
  // Windows: sem diferença de maiúsculas, com `/` no resultado.
  expect(changePath("C:\\Users\\dev\\Repo\\src\\c.ts", ["c:\\users\\dev\\repo"])).toBe("src/c.ts");
  expect(changePath("D:\\outro\\c.ts", ["C:\\repo"])).toBe("D:\\outro\\c.ts");
  // A própria pasta não vira texto vazio.
  expect(changePath("/home/dev/repo", roots)).toBe("/home/dev/repo");
});

test("o tipo da ferramenta vem do nome das CLIs; nome desconhecido é ferramenta", () => {
  expect(workKind("Bash")).toBe("command");
  expect(workKind("shell")).toBe("command");
  expect(workKind("file_change")).toBe("edit");
  expect(workKind("Grep")).toBe("search");
  expect(["PowerShell", "run_command", "read_file", "write_file"].map(workKind)).toEqual(["command", "command", "read", "edit"]);
  expect(workKind("mcp__agent-vision__delegate")).toBe("other");
});

test("edição e leitura contam arquivos diferentes; o resto conta chamadas, na ordem em que aparecem", () => {
  expect(workCounts([
    { kind: "command" },
    { kind: "edit", files: ["a.ts"] },
    { kind: "edit", files: ["a.ts"] },
    { kind: "command" },
    { kind: "edit", files: ["b.ts"] },
  ])).toEqual([{ kind: "command", count: 2 }, { kind: "edit", count: 2 }]);
  // Sem o caminho de alguma chamada, conta as chamadas.
  expect(workCounts([{ kind: "read", files: ["a.ts"] }, { kind: "read" }])).toEqual([{ kind: "read", count: 2 }]);
});

test("os caminhos saem de file_path, path e da lista de mudanças do Codex", () => {
  expect(inputFiles({ file_path: "/r/a.ts", old_string: "x" })).toEqual(["/r/a.ts"]);
  expect(inputFiles([{ path: "/r/README.md", kind: "update" }, { path: "/r/b.md" }])).toEqual(["/r/README.md", "/r/b.md"]);
  expect(inputFiles({ changes: [{ path: "c.rs" }] })).toEqual(["c.rs"]);
  expect(inputFiles({ Path: "/projeto/b.txt" })).toEqual(["/projeto/b.txt"]);
  expect(inputFiles("texto")).toEqual([]);
});

test("as mudanças do turno somam linhas por arquivo e ignoram chamadas que falharam", () => {
  expect(fileChanges([
    { name: "Edit", input: { file_path: "a.ts", old_string: "x", new_string: "y\nz" }, failed: false },
    { name: "Edit", input: { file_path: "a.ts", old_string: "p\nq", new_string: "r" }, failed: false },
    { name: "Write", input: { file_path: "b.ts", content: "1\n2\n3" }, failed: false },
    { name: "Edit", input: { file_path: "c.ts", old_string: "x", new_string: "y" }, failed: true },
    { name: "Bash", input: { command: "ls" }, failed: false },
  ])).toEqual([
    { path: "a.ts", added: 3, removed: 3 },
    { path: "b.ts", added: 3, removed: 0 },
  ]);
  // A quebra no fim do arquivo não é mais uma linha.
  expect(fileChanges([{ name: "Write", input: { file_path: "b.ts", content: "1\n2\n3\n" }, failed: false }])).toEqual([{ path: "b.ts", added: 3, removed: 0 }]);
  // Encurtado pela retenção: vale o tamanho que o evento diz.
  expect(fileChanges([{ name: "Write", input: { file_path: "b.ts", content: "1\n2" }, failed: false, full: { chars: 90_000, lines: 3000 } }]))
    .toEqual([{ path: "b.ts", added: 3000, removed: 0 }]);
  // Eventos antigos sem diff no histórico ficam sem contagem.
  expect(fileChanges([{ name: "file_change", input: [{ path: "d.md", kind: "update" }], failed: false }]))
    .toEqual([{ path: "d.md", added: null, removed: null }]);
  expect(fileChanges([
    { name: "file_change", input: [{ path: "d.md", kind: "update", added: 2, removed: 1 }], failed: false },
    { name: "file_change", input: [{ path: "d.md", kind: "update", added: 3, removed: 0 }], failed: false },
  ])).toEqual([{ path: "d.md", added: 5, removed: 1 }]);
  expect(fileChanges([
    { name: "file_change", input: [{ path: "d.md", kind: "update" }], failed: false },
    { name: "file_change", input: [{ path: "d.md", kind: "update", added: 3, removed: 1 }], failed: false },
  ])).toEqual([{ path: "d.md", added: 3, removed: 1, partial: true }]);
});

test("a linha que só serviu de âncora não entra na conta do turno", () => {
  expect(fileChanges([
    { name: "Edit", input: { file_path: "a.ts", old_string: "ancora", new_string: "ancora\nnova" }, failed: false },
    { name: "MultiEdit", input: { file_path: "a.ts", edits: [{ old_string: "x\ny", new_string: "x\nz" }, null] }, failed: false },
  ])).toEqual([{ path: "a.ts", added: 2, removed: 1 }]);
});

test("a conversa soma as edições de todos os turnos, sem as que falharam", () => {
  const messages = [
    { id: "a1", role: "assistant", parts: [
      { type: "tool-call", id: "e1", name: "Edit", input: { file_path: "/p/a.ts", old_string: "x", new_string: "y\nz" } },
      { type: "tool-result", toolCallId: "e1", content: "ok", state: "complete" },
    ] },
    { id: "u1", role: "user", parts: [{ type: "text", content: "mais" }] },
    { id: "a2", role: "assistant", parts: [
      { type: "tool-call", id: "e2", name: "Edit", input: { file_path: "/p/a.ts", old_string: "z", new_string: "w" } },
      { type: "tool-result", toolCallId: "e2", content: "ok", state: "complete" },
      { type: "tool-call", id: "e3", name: "Write", input: { file_path: "/p/b.ts", content: "n" } },
      { type: "tool-result", toolCallId: "e3", content: "erro", state: "error" },
    ] },
  ] as unknown as UIMessage[];
  expect(conversationChanges(messages)).toEqual([{ path: "/p/a.ts", added: 3, removed: 2 }]);
});

test("cada arquivo editado leva o diff das edições dele, na ordem, sem as que falharam", () => {
  const call = (id: string, name: string, input: object, state = "complete") => [
    { type: "tool-call", id, name, input }, { type: "tool-result", toolCallId: id, content: "", state },
  ];
  const messages = [{ id: "a1", role: "assistant", parts: [
    ...call("e1", "Edit", { file_path: "/p/a.ts", old_string: "x", new_string: "y" }),
    ...call("e2", "Write", { file_path: "/p/b.ts", content: "um\ndois\n" }),
    ...call("e3", "Edit", { file_path: "/p/a.ts", old_string: "p", new_string: "q" }),
    ...call("e4", "Edit", { file_path: "/p/c.ts", old_string: "1", new_string: "2" }, "error"),
    ...call("e5", "Read", { file_path: "/p/d.ts" }),
  ] }] as unknown as UIMessage[];
  expect(conversationEdits(messages)).toEqual([
    { path: "/p/a.ts", added: 2, removed: 2, patch: "@@ @@\n-x\n+y\n@@ @@\n-p\n+q" },
    { path: "/p/b.ts", added: 2, removed: 0, patch: "@@ @@\n+um\n+dois" },
  ]);
});

test("o arquivo que a retenção encurtou conta as linhas que tinha, do evento até os arquivos da conversa", () => {
  const ts = "2027-01-01T00:00:00Z";
  const messages = transcriptMessages([
    { task_id: "t", seq: 1, ts, type: "tool_call", id: "w", name: "Write", input: { file_path: "/p/b.ts", content: "um\ndo" }, full_content: { chars: 90_000, lines: 3000 } },
    { task_id: "t", seq: 2, ts, type: "tool_result", id: "w", output: "ok", is_error: false },
  ] as TaskEvent[]);
  expect(conversationEdits(messages)).toEqual([{ path: "/p/b.ts", added: 3000, removed: 0, patch: "@@ @@\n+um\n+do\n …" }]);
});

test("a edição do Oh My Pi, que diz o arquivo no cabeçalho do patch, entra nos arquivos alterados", () => {
  // Como sai no stream do omp (`crates/core/src/adapters/fixtures/omp1.jsonl`): a entrada é só o texto do patch.
  const input = { input: "[a.txt#4877]\nPUT 1.=1:\n+linha 1" };
  expect(inputFiles(input)).toEqual(["a.txt"]);
  // Sem o trecho trocado na entrada, as linhas ficam sem contagem, em vez de "+0 −0".
  expect(fileChanges([{ name: "edit", input, failed: false }])).toEqual([{ path: "a.txt", added: null, removed: null }]);
  const many = "*** Begin Patch\n[src/b.ts#1A2B]\nCUT 2.=3\n[greet.py#A1B2]\nPUT 5.=5:\n+greet(\"[x#0000]\")\nMV \"lib/bem vindo.py\"\n*** End Patch";
  expect(inputFiles({ input: many })).toEqual(["src/b.ts", "lib/bem vindo.py"]);
  // Um `input` de texto qualquer não é um patch.
  expect(inputFiles({ input: "resuma [isto#1234] para mim" })).toEqual([]);
});

test("o apply_patch das sessões do Codex, que vem como texto, entra nos arquivos alterados", () => {
  // Como o daemon lê a sessão local (`custom_tool_call`): a entrada é o próprio texto do patch.
  const patch = "*** Begin Patch\n*** Update File: src/a.rs\n*** Move to: src/b.rs\n@@\n-x\n+y\n*** Add File: c.md\n+z\n*** Delete File: velho.rs\n*** End Patch";
  expect(inputFiles(patch)).toEqual(["src/b.rs", "c.md", "velho.rs"]);
  expect(inputFiles({ input: patch })).toEqual(["src/b.rs", "c.md", "velho.rs"]);
  expect(fileChanges([{ name: "apply_patch", input: "*** Begin Patch\n*** Update File: README.md\n@@\n-a\n+b\n*** End Patch", failed: false }]))
    .toEqual([{ path: "README.md", added: null, removed: null }]);
  // Um script que só cita um patch não edita por esta entrada.
  expect(inputFiles("text(await tools.apply_patch(x))\n*** Update File: nada.rs")).toEqual([]);
});

test("o glob do Oh My Pi conta como busca, como o Glob do Claude Code", () => {
  // O omp roda em só leitura com `--tools=read,grep,glob` (`adapters/omp.rs`).
  expect(["read", "grep", "glob"].map(workKind)).toEqual(["read", "search", "search"]);
});
