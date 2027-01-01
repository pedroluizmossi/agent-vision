import { expect, test } from "vitest";
import { applyLive, revertLive } from "./live-draft";

test("atualiza o trecho ditado ao vivo no lugar e preserva o rascunho anterior", () => {
  const first = applyLive("Já tinha texto", null, "abra o");
  expect(first.text).toBe("Já tinha texto\n\nabra o");

  const second = applyLive(first.text, first.slot, "abra o cargo toml");
  expect(second.text).toBe("Já tinha texto\n\nabra o cargo toml");

  const done = applyLive(second.text, second.slot, "Abra o Cargo.toml.");
  expect(done.text).toBe("Já tinha texto\n\nAbra o Cargo.toml.");
});

test("cancelar remove o trecho ditado e restaura o rascunho original exato", () => {
  const first = applyLive("Rascunho   ", null, "texto parcial");
  expect(first.text).toBe("Rascunho\n\ntexto parcial");
  expect(revertLive(first.text, first.slot)).toBe("Rascunho   ");

  const fromEmpty = applyLive("", null, "falando");
  expect(revertLive(fromEmpty.text, fromEmpty.slot)).toBe("");
});

test("acompanha edições feitas antes ou depois do trecho ditado", () => {
  const first = applyLive("Oi", null, "mundo");
  expect(first.text).toBe("Oi\n\nmundo");

  const editedBefore = "Oi pessoal\n\nmundo!";
  const updated = applyLive(editedBefore, first.slot, "mundo novo");
  expect(updated.text).toBe("Oi pessoal\n\nmundo novo!");
  expect(revertLive(updated.text, updated.slot)).toBe("Oi pessoal!");
});

test("não sobrescreve edição manual feita dentro do próprio trecho ditado", () => {
  const first = applyLive("Oi", null, "mundo");
  const manual = "Oi\n\nPedro";
  expect(applyLive(manual, first.slot, "mundo novo").text).toBe("Oi\n\nPedro");
  expect(revertLive(manual, first.slot)).toBe("Oi\n\nPedro");
});

test("texto vazio remove o trecho parcial da caixa", () => {
  const first = applyLive("Oi", null, "hmm");
  const cleared = applyLive(first.text, first.slot, "");
  expect(cleared).toEqual({ text: "Oi", slot: null });
});
