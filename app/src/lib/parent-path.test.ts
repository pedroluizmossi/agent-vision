import { expect, test } from "vitest";
import { parentPath } from "./paths";

test("a pasta de cima segue o separador do sistema", () => {
  expect(parentPath("/dev/pedidos/web")).toBe("/dev/pedidos");
  expect(parentPath("/dev/pedidos/web/")).toBe("/dev/pedidos");
  expect(parentPath("C:\\dev\\pedidos\\web")).toBe("C:\\dev\\pedidos");
  expect(parentPath("C:/dev/pedidos")).toBe("C:/dev");
  expect(parentPath("/dev")).toBe("");
});
