import { expect, test } from "vitest";
import { dropImageMark, insertImageMarks, shiftImageMarks, stripImageMarks } from "./image-marks";

test("insere no cursor, separado do texto, e troca a seleção", () => {
  expect(insertImageMarks("", ["[Imagem 1]"], 0)).toEqual({ text: "[Imagem 1] ", caret: 11 });
  expect(insertImageMarks("veja aqui", ["[Imagem 1]", "[Imagem 2]"], 4)).toEqual({ text: "veja [Imagem 1] [Imagem 2] aqui", caret: 26 });
  expect(insertImageMarks("veja isto", ["[Imagem 1]"], 5, 9).text).toBe("veja [Imagem 1] ");
});

test("tirar uma imagem renumera as seguintes, nos dois idiomas", () => {
  expect(dropImageMark("a [Imagem 1] b [Image 2] c [Imagem 3]", 2)).toBe("a [Imagem 1] b c [Imagem 2]");
});

test("desloca e limpa os marcadores", () => {
  expect(shiftImageMarks("[Imagem 1] e [Imagem 2]", 2)).toBe("[Imagem 3] e [Imagem 4]");
  expect(stripImageMarks("compare [Imagem 1] com [Imagem 2]")).toBe("compare com");
});
