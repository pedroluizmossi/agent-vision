import { expect, test } from "vitest";
import { templateVariables } from "./template-vars";

// A mesma regra do `template_vars.rs` do daemon: o que o app pede é o que o daemon preenche.
test("variáveis como no daemon: limite em bytes e o `}}` seguinte", () => {
  expect(templateVariables("{{ticket}} e {{módulo}} e {{ticket}}")).toEqual(["ticket", "módulo"]);
  // 38 caracteres, 42 bytes: o daemon não preenche.
  expect(templateVariables("{{configuração_da_integração_principal_x}}")).toEqual([]);
  expect(templateVariables("{{{x}}}")).toEqual([]);
  expect(templateVariables("{{ a b }} {{sem fim")).toEqual([]);
});
