import { readFileSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";
import {
  addInput, addStep, freeId, moveStep, readWorkflow, references, removeInput, removeStep, renameInput, renameStep, setIn, setNeeds, setStep, setStepInput, stepEdges, stepLevels, stepOfPath,
} from "./workflow-doc";

const CHAIN = `version: 3
name: x
limits: { max_duration: 15m } # prazo
steps:
  # quem lê
  - id: ler
    agent: codex
    prompt: |
      Leia o projeto.
      Não edite.
    worktree: true # numa cópia
  - id: ok
    type: confirm
    message: Pode?
    reviews: ler
  - { id: fim, agent: claude, prompt: "use {{ steps.ler.output }}", when: "succeeded('ler') and steps.ler.json.nota > 5" }
`;

const templates = resolve(__dirname, "../../../crates/core/src/workflows/templates");

describe("leitura", () => {
  test("os passos com o tipo, a linha e quem vem antes", () => {
    const doc = readWorkflow(CHAIN);
    expect(doc.steps.map((s) => [s.id, s.type, s.line])).toEqual([["ler", "agent", 6], ["ok", "confirm", 12], ["fim", "agent", 16]]);
    expect(doc.maxDuration).toBe("15m");
    expect(stepEdges(doc.steps)).toEqual([{ source: 0, target: 1 }, { source: 1, target: 2 }]);
    expect(stepOfPath("steps[2].prompt")).toBe(2);
    expect(stepOfPath("limits.max_duration")).toBeUndefined();
  });

  test("com needs vale o grafo, e um ciclo não trava o desenho", () => {
    const graph = readWorkflow("steps:\n  - {id: a, agent: claude, needs: []}\n  - {id: b, tool: x__y, needs: []}\n  - {id: c, op: concat, needs: [a, b]}\n").steps;
    expect(graph.map((s) => s.type)).toEqual(["agent", "tool", "reduce"]);
    expect(stepLevels(3, stepEdges(graph))).toEqual([0, 0, 1]);
    const cycle = readWorkflow("steps:\n  - {id: a, needs: [b]}\n  - {id: b, needs: [a]}\n").steps;
    expect(stepLevels(2, stepEdges(cycle))).toHaveLength(2);
  });

  test("texto que não é YAML não se edita por aqui, e volta como está", () => {
    for (const broken of ["steps: [", "- lista", "a: 1\na: 2\n"]) {
      expect(readWorkflow(broken)).toMatchObject({ broken: true, steps: [] });
      expect(setIn(broken, ["title"], "x")).toBe(broken);
    }
    expect(readWorkflow("").broken).toBe(false);
  });

  test("o que um passo pode citar: entradas, saídas anteriores, os campos do JSON e o item do laço", () => {
    const doc = readWorkflow(readFileSync(join(templates, "pt/orchestrate-fast.yaml"), "utf8"));
    expect(references(doc, 0)).toEqual(["inputs.pedido"]);
    expect(references(doc, 2)).toEqual(["item", "inputs.pedido", "steps.dividir.output", "steps.dividir.json.resumo", "steps.dividir.json.partes"]);
    expect(references(doc, 3)).toContain("steps.executar.outputs.result");
  });
});

describe("escrita", () => {
  test("mudar e desfazer devolve o arquivo dos modelos igual, com os comentários", () => {
    for (const language of ["pt", "en"]) {
      for (const file of readdirSync(join(templates, language))) {
        const source = readFileSync(join(templates, language, file), "utf8");
        const { title } = readWorkflow(source);
        expect(setIn(setIn(source, ["title"], "Outro"), ["title"], title), `${language}/${file}`).toBe(source);
      }
    }
  });

  test("um campo muda sem mexer no resto; várias linhas viram um bloco", () => {
    expect(setStep(CHAIN, 0, { prompt: "Leia: tudo" })).toBe(CHAIN.replace("prompt: |\n      Leia o projeto.\n      Não edite.", 'prompt: "Leia: tudo"'));
    const two = setStep(CHAIN, 1, { message: "Pode?\nResponda." });
    expect(two).toBe(CHAIN.replace("message: Pode?", "message: |\n      Pode?\n      Responda."));
    expect(setStep(CHAIN, 0, { worktree: undefined, timeout: "10m" })).toContain("      Não edite.\n    timeout: 10m\n");
    // Texto que o YAML leria como número ou verdadeiro/falso ganha aspas; valor já tipado, não.
    const typed = setStep(CHAIN, 0, { effort: "5", worktree: false, output: { format: "json" } });
    expect(typed).toContain('effort: "5"');
    expect(typed).toContain("worktree: false # numa cópia");
    expect(typed).toContain("output: { format: json }");
  });

  test("chave do topo que falta entra no lugar dela", () => {
    const titled = setIn(setIn(CHAIN, ["title"], "Meu fluxo"), ["description"], "Lê");
    expect(titled.split("\n").slice(0, 5)).toEqual(["version: 3", "name: x", "title: Meu fluxo", "description: Lê", "limits: { max_duration: 15m } # prazo"]);
  });

  test("acrescentar respeita a ordem ou o grafo; tirar religa quem dependia", () => {
    const added = readWorkflow(addStep(CHAIN, { id: "novo", type: "confirm", message: "a\nb" }, 0)).steps;
    expect(added.map((s) => s.id)).toEqual(["ler", "novo", "ok", "fim"]);
    expect(added.some((s) => s.needs)).toBe(false);

    const graph = setNeeds(CHAIN, 2, ["ler"]);
    expect(readWorkflow(graph).steps.map((s) => s.needs)).toEqual([undefined, ["ler"], ["ler"]]);
    const more = addStep(graph, { id: "novo", agent: "codex", prompt: "x" });
    expect(more).toContain("needs: [fim]");
    const chained = setNeeds(graph, 2, ["ok"]);
    expect(readWorkflow(removeStep(chained, 1)).steps.map((s) => s.needs)).toEqual([undefined, ["ler"]]);
    expect(readWorkflow(addStep("version: 3\nname: x\n", { id: "a", agent: "codex" })).steps).toHaveLength(1);
    expect(readWorkflow(moveStep(CHAIN, 2, 0)).steps.map((s) => s.id)).toEqual(["fim", "ler", "ok"]);
  });

  test("renomear leva junto tudo o que cita o passo", () => {
    const renamed = renameStep(setNeeds(CHAIN, 2, ["ler"]), 0, "leitura");
    expect(renamed).not.toMatch(/\bler\b/);
    expect(renamed).toContain("use {{ steps.leitura.output }}");
    expect(renamed).toContain("succeeded('leitura') and steps.leitura.json.nota > 5");
    expect(renamed).toContain("reviews: leitura");
    expect(freeId(["a", "a_2"], "a")).toBe("a_3");
  });

  test("entradas entram antes dos passos, uma por linha, e a última leva a chave embora", () => {
    const one = addInput(CHAIN, { id: "pedido", prompt: "O que mudar", type: "text", required: true });
    expect(one).toContain("name: x\ninputs:\n  - { id: pedido, prompt: O que mudar, type: text, required: true }\nlimits:");
    expect(readWorkflow(one).inputs).toEqual([{ id: "pedido", prompt: "O que mudar", type: "text", required: true, default: "", choices: [] }]);
    expect(setIn(one, ["inputs", 0, "choices"], ["a", "b"])).toContain("required: true, choices: [a, b] }");
    expect(removeInput(one, 0)).toBe(CHAIN);
    const cited = setStep(one, 0, { prompt: "{{ inputs.pedido }} e {{ inputs.pedido_2 }}" });
    expect(renameInput(cited, 0, "tema")).toContain("{{ inputs.tema }} e {{ inputs.pedido_2 }}");
  });

  test("um limite que falta nasce no lugar dele", () => {
    const none = CHAIN.replace("limits: { max_duration: 15m } # prazo\n", "");
    expect(setIn(none, ["limits", "max_parallel"], 3)).toBe(CHAIN.replace("{ max_duration: 15m } # prazo", "{ max_parallel: 3 }"));
    expect(setIn(CHAIN, ["limits", "max_parallel"], 3)).toContain("limits: { max_duration: 15m, max_parallel: 3 } # prazo");
  });

  test("editar sob nó nulo (limits:, passo - ou entrada -) não lança erro", () => {
    const nullLimits = "version: 3\nname: x\nlimits:\nsteps: []\n";
    expect(readWorkflow(setIn(nullLimits, ["limits", "max_duration"], "10m")).maxDuration).toBe("10m");
    const nullStep = "version: 3\nname: x\nsteps:\n  -\n";
    expect(readWorkflow(setStep(nullStep, 0, { name: "Primeiro" })).steps[0]?.label).toBe("Primeiro");
    const nullInput = "version: 3\nname: x\ninputs:\n  -\nsteps: []\n";
    expect(readWorkflow(setIn(nullInput, ["inputs", 0, "prompt"], "Qual?")).inputs[0]?.prompt).toBe("Qual?");
  });

  test("setStepInput preserva comentários e blocos multilinha dos outros argumentos", () => {
    const src = `version: 3
name: x
steps:
  - id: comentar
    type: tool
    tool: github__comentar
    inputs:
      pr: 12 # número do PR
      texto: |
        Linha 1
        Linha 2
`;
    const edited = setStepInput(src, 0, "pr", 15);
    expect(edited).toContain("pr: 15 # número do PR");
    expect(edited).toContain("texto: |\n        Linha 1\n        Linha 2");
    const cleared = setStepInput(setStepInput(edited, 0, "pr", undefined), 0, "texto", undefined);
    expect(cleared).not.toContain("inputs:");
  });

  test("tirar o único passo com needs não faz os outros passarem a esperar um pelo outro", () => {
    const source = `version: 1
steps:
  - id: a
    run: echo a
  - id: b # em paralelo
    run: echo b
  - id: c
    run: echo c
    needs: [a]
`;
    expect(stepEdges(readWorkflow(source).steps)).toEqual([{ source: 0, target: 2 }]);
    const removed = removeStep(source, 2);
    expect(stepEdges(readWorkflow(removed).steps)).toEqual([]);
    expect(removed).toContain("- id: b # em paralelo\n    run: echo b\n    needs: []\n");
    // O passo que guardava o `needs: []` também pode sair, e um passo sozinho não precisa dele.
    const three = addStep(source, { id: "d", run: "echo d" }, 1);
    const withoutC = removeStep(setStep(three, 2, { needs: undefined }), 3);
    expect(stepEdges(readWorkflow(withoutC).steps)).toEqual([]);
    expect(stepEdges(readWorkflow(removeStep(withoutC, 1)).steps)).toEqual([]);
    expect(removeStep(removed, 1)).not.toContain("needs");
    // Sem `needs` em nenhum, a ordem do arquivo continua valendo.
    expect(removeStep(source.replace("    needs: [a]\n", ""), 1)).not.toContain("needs");
  });

  test("renameStep atualiza worktree: <id> e removeStep não cria autodependência em ciclo", () => {
    const withWorktree = `version: 3
name: x
steps:
  - id: propor
    agent: codex
    worktree: true
    prompt: x
  - id: revisar
    agent: claude
    worktree: propor
    prompt: y
`;
    const renamed = renameStep(withWorktree, 0, "plano");
    expect(renamed).toContain("worktree: plano");
    expect(renamed).not.toContain("worktree: propor");

    const cycle = "version: 3\nname: x\nsteps:\n  - { id: a, agent: codex, needs: [b] }\n  - { id: b, agent: codex, needs: [a] }\n";
    const afterRemove = readWorkflow(removeStep(cycle, 1));
    expect(afterRemove.steps.map((s) => [s.id, s.needs])).toEqual([["a", []]]);
  });
});
