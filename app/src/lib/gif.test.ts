import { describe, expect, test } from "vitest";
import { gifPlayDurationMs, isGifBlob, parseGif } from "./gif";

/** Monta um GIF89a mínimo em memória com os atrasos (em centésimos de segundo) de cada quadro. */
function makeGif(delaysCs: number[], { globalColorTable = false }: { globalColorTable?: boolean } = {}): Uint8Array {
  const out: number[] = [
    // GIF89a
    0x47, 0x49, 0x46, 0x38, 0x39, 0x61,
    // 2x2, flags, bg, aspect
    0x02, 0x00, 0x02, 0x00, globalColorTable ? 0x80 : 0x00, 0x00, 0x00,
  ];
  if (globalColorTable) {
    // Tabela global de 2 cores (6 bytes).
    out.push(0, 0, 0, 255, 255, 255);
  }
  for (const cs of delaysCs) {
    // Graphic Control Extension (0x21 0xF9 0x04 packed delayLo delayHi transp 0x00)
    out.push(0x21, 0xf9, 0x04, 0x00, cs & 0xff, (cs >> 8) & 0xff, 0x00, 0x00);
    // Image Descriptor (0x2C x y w h packed) + LZW min code size + 1 sub-block + terminator
    out.push(0x2c, 0, 0, 0, 0, 2, 0, 2, 0, 0x00, 0x02, 0x01, 0x00, 0x00);
  }
  out.push(0x3b); // Trailer
  return new Uint8Array(out);
}

describe("parseGif", () => {
  test("distingue GIF estático de GIF animado e soma a duração do ciclo", () => {
    expect(parseGif(makeGif([10]))).toEqual({ animated: false, frames: 1, loopMs: 100 });
    expect(parseGif(makeGif([50, 100, 150], { globalColorTable: true }))).toEqual({
      animated: true,
      frames: 3,
      loopMs: 3000,
    });
  });

  test("aplica o mínimo de 100 ms para atrasos 0 ou 10 ms, como os navegadores", () => {
    expect(parseGif(makeGif([0, 1, 20]))).toEqual({ animated: true, frames: 3, loopMs: 400 });
  });

  test("rejeita bytes que não são GIF", () => {
    expect(parseGif(new Uint8Array([0x89, 0x50, 0x4e, 0x47]))).toBeNull();
    expect(parseGif(new Uint8Array())).toBeNull();
  });
});

describe("gifPlayDurationMs", () => {
  test("toca duas voltas dentro da faixa de 3 s a 12 s", () => {
    expect(gifPlayDurationMs({ animated: true, frames: 4, loopMs: 500 })).toBe(3000);
    expect(gifPlayDurationMs({ animated: true, frames: 10, loopMs: 2500 })).toBe(5000);
    expect(gifPlayDurationMs({ animated: true, frames: 40, loopMs: 9000 })).toBe(12000);
    expect(gifPlayDurationMs(null)).toBe(5000);
  });
});

describe("isGifBlob", () => {
  test("confia no MIME do blob e usa a extensão só quando ele falta", () => {
    expect(isGifBlob(new Blob([], { type: "image/gif" }))).toBe(true);
    expect(isGifBlob(new Blob([], { type: "image/png" }), "animacao.gif")).toBe(false);
    expect(isGifBlob(new Blob([]), "evidencia.gif?v=1")).toBe(true);
    expect(isGifBlob(null, "foto.png")).toBe(false);
  });
});
