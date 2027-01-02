import { expect, test } from "vitest";
import { pluginToReview } from "./plugin-review";

test("acha o plugin na saída da av, também no Windows e com outras linhas em volta", () => {
  expect(pluginToReview("instalado e desligado: ...\r\nagent-vision:plugin-review contador\r\n")).toBe("contador");
  expect(pluginToReview("agent-vision:plugin-review um\nagent-vision:plugin-review meu-plugin\nexit 0")).toBe("meu-plugin");
});

test("o que não é a marca inteira não vira cartão", () => {
  for (const output of [undefined, [], "", "contador instalado", "agent-vision:plugin-review ../x", "agent-vision:plugin-review A", "x agent-vision:plugin-review contador"]) {
    expect(pluginToReview(output)).toBeNull();
  }
});
