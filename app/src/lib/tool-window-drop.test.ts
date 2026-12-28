import { expect, test } from "vitest";
import { dropAt, type DropGeometry } from "./tool-window-drop";

const geometry: DropGeometry = {
  area: { left: 0, top: 100, right: 1080, bottom: 900 }, leftStripe: 40, rightStripe: 1040,
  middles: { left: [120], right: [120, 156], bottom: [850, 880] }, split: 480,
};
const at = (x: number, y: number) => {
  const drop = dropAt(x, y, geometry);
  return drop && `${drop.anchor} ${drop.index ?? "tela"}`;
};

test("todo ponto da faixa é um alvo, também o vazio entre os grupos e um pouco além dela", () => {
  expect([at(20, 110), at(20, 300), at(20, 479)]).toEqual(["left 0", "left 1", "left 1"]);
  expect([at(20, 500), at(20, 860), at(20, 899)]).toEqual(["bottom 0", "bottom 1", "bottom 2"]);
  expect([at(1060, 110), at(1060, 140), at(1060, 700)]).toEqual(["right 0", "right 1", "right 2"]);
  expect([at(55, 300), at(1025, 700)]).toEqual(["left 1", "right 2"]);
  // Fora da janela vale a borda mais próxima.
  expect([at(-50, 300), at(1300, 950)]).toEqual(["left 1", "right 2"]);
});

test("na tela a janela encaixa na borda mais próxima, e o miolo e o cabeçalho não mudam nada", () => {
  expect([at(200, 400), at(900, 400), at(540, 800)]).toEqual(["left tela", "right tela", "bottom tela"]);
  expect([at(540, 400), at(540, 50), at(20, 50)]).toEqual([null, null, null]);
});
