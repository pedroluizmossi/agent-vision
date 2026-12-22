import { describe, expect, it } from "vitest";
import { parseSrgb } from "./appearance";

describe("parseSrgb", () => {
  it("lê a cor calculada em color(srgb ...) e em rgb()", () => {
    expect(parseSrgb("color(srgb 0.0863 0.0941 0.1098)")).toEqual([22, 24, 28]);
    expect(parseSrgb("color(srgb 1 0.5 0 / 0.4)")).toEqual([255, 128, 0]);
    expect(parseSrgb("rgb(197, 200, 198)")).toEqual([197, 200, 198]);
    expect(parseSrgb("rgba(10, 20, 30, 0.5)")).toEqual([10, 20, 30]);
    expect(parseSrgb("rgb(10 20 30)")).toEqual([10, 20, 30]);
  });

  it("devolve null para o que não entende, e quem chama usa o canvas", () => {
    expect(parseSrgb("oklch(0.9 0.01 250)")).toBeNull();
    expect(parseSrgb("")).toBeNull();
  });
});
