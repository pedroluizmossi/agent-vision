import { expect, test } from "vitest";
import type { Catalog, Project, SharedProject } from "@/api";
import { readWorkflow, renameInput, setStep } from "./workflow-doc";
import { findNamed, inputOf, missingGrant, shareCommand, stepProjects, stepWrites } from "./workflow-machine";

const project = (patch: Partial<SharedProject> = {}): SharedProject => ({ id: "cccccccc-0000-4000-8000-000000000003", name: "site", git: true, permissions: [], full: false, ...patch });

test("a máquina se acha pelo nome, pelo id ou por um começo de id que só ela tem", () => {
  const list = [{ id: "aa10", name: "servidor" }, { id: "aa20", name: "notebook" }, { id: "bb30", name: "aa10" }];
  expect(findNamed(list, "notebook")?.id).toBe("aa20");
  // Um nome vale mais que um id igual.
  expect(findNamed(list, "aa10")?.id).toBe("bb30");
  expect(findNamed(list, "bb")?.id).toBe("bb30");
  expect(findNamed(list, "aa")).toBeUndefined();
  expect(findNamed(list, "")).toBeUndefined();
});

test("falta o que o passo precisa: conversar, trocar commits, git e, se escreve, acesso total", () => {
  expect(missingGrant(project(), false)).toEqual({ permissions: ["talk", "code"], full: false, git: false });
  expect(missingGrant(project({ permissions: ["talk", "code"] }), false)).toBeNull();
  expect(missingGrant(project({ permissions: ["talk", "code"] }), true)).toEqual({ permissions: [], full: true, git: false });
  expect(missingGrant(project({ permissions: ["talk", "code"], full: true, git: false }), true)).toEqual({ permissions: [], full: false, git: true });
  expect(["full", "edit", "unattended", "read-only"].map((permission) => stepWrites({ permission }))).toEqual([true, true, true, false]);
});

test("o comando mantém o que já estava liberado, porque liberar de novo troca tudo", () => {
  const held = project({ permissions: ["publish", "review"], full: true });
  expect(shareCommand(held, [held], false)).toBe("av machine share site --allow talk,review,publish,code --full");
  expect(shareCommand(project(), [project()], false)).toBe("av machine share site --allow talk,code");
  expect(shareCommand(project(), [project()], true)).toBe("av machine share site --allow talk,code --full");
});

test("o nome que vem da máquina só entra no comando se for simples e único", () => {
  const command = (name: string, others: SharedProject[] = []) => shareCommand(project({ name }), [project({ name }), ...others], false).split(" --allow")[0];
  expect(command("minha loja")).toBe('av machine share "minha loja"');
  for (const name of ['x"; rm -rf ~', "$(id)", "--full", "..", "a`b", "a\nb", "%PATH%"]) expect(command(name), name).toBe(`av machine share ${project().id}`);
  expect(command("site", [project({ id: "outro" })])).toBe(`av machine share ${project().id}`);
});

test("sem dizer o projeto, confere os que têm o nome de um daqui; uma entrada só se sabe ao rodar", () => {
  const catalog: Catalog = { agents: [], presets: [], projects: [project(), project({ id: "p2", name: "api" })] };
  const here = [{ id: "x", name: "api" }] as Project[];
  expect(stepProjects(catalog, "", here).map((p) => p.name)).toEqual(["api"]);
  expect(stepProjects(catalog, "site", here).map((p) => p.name)).toEqual(["site"]);
  expect(stepProjects(catalog, "{{ inputs.projeto }}", here)).toEqual([]);
  expect(stepProjects(catalog, "sumiu", here)).toEqual([]);
});

const SOURCE = `version: 3
name: w
inputs:
  - { id: onde, prompt: Onde rodar, type: string }
steps:
  - id: api # a parte do servidor
    agent: codex
    machine: servidor # o de casa
    machine_project: "site novo"
    permission: full
    prompt: |
      Faça.
      Teste.
  - id: tela
    agent: claude
    machine: "{{inputs.onde}}"
    prompt: Faça
`;

test("máquina e projeto escritos à mão sobrevivem às outras mudanças, com os comentários", () => {
  expect(setStep(SOURCE, 0, { name: "API" })).toBe(SOURCE.replace("      Teste.\n", "      Teste.\n    name: API\n"));
  expect(setStep(SOURCE, 0, { machine: "notebook", machine_project: undefined })).toBe(SOURCE.replace("machine: servidor", "machine: notebook").replace('    machine_project: "site novo"\n', ""));
  // Trocar o id da entrada leva junto quem a cita.
  const renamed = renameInput(SOURCE, 0, "maquina");
  expect(inputOf(String(readWorkflow(renamed).steps[1]!.fields.machine))).toBe("maquina");
  // Uma entrada e um nome só de números voltam a ser lidos como texto.
  const written = readWorkflow(setStep(SOURCE, 0, { machine: "{{ inputs.onde }}", machine_project: "2026" })).steps[0]!;
  expect([written.fields.machine, written.fields.machine_project]).toEqual(["{{ inputs.onde }}", "2026"]);
});
