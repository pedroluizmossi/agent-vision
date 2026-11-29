import { describe, expect, test } from "vitest";
import { textMotion } from "./text-motion";

describe("textMotion", () => {
  test("anima palavra a palavra com teto de atraso e cursor por padrão", () => {
    const motion = textMotion({ textAnimation: "fade", textCaret: true, reduceMotion: "system" }, false);
    expect(motion.caret).toBe(true);
    expect(motion.animate).toMatchObject({ animation: "fadeIn", sep: "word" });
    expect(motion.animate!.maxBacklogMs).toBeLessThanOrEqual(400);
    expect(textMotion({ textAnimation: "blur", textCaret: true, reduceMotion: "never" }, true).animate?.animation).toBe("blurIn");
    expect(textMotion({ textAnimation: "slide", textCaret: true, reduceMotion: "never" }, false).animate?.animation).toBe("slideUp");
  });

  test("desligada mantém só o cursor; reduzir animações desliga os dois", () => {
    expect(textMotion({ textAnimation: "off", textCaret: true, reduceMotion: "never" }, false)).toEqual({ animate: null, caret: true });
    expect(textMotion({ textAnimation: "fade", textCaret: true, reduceMotion: "always" }, false)).toEqual({ animate: null, caret: false });
    expect(textMotion({ textAnimation: "fade", textCaret: true, reduceMotion: "system" }, true)).toEqual({ animate: null, caret: false });
  });
});
