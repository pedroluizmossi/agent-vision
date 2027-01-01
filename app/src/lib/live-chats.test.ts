import { expect, test } from "vitest";
import { changeChats, CHAT_SIZE, chatSize, MIN_CHAT_SIZE, type SavedChats } from "./live-chats";

test("o tamanho respeita o mínimo, e o que não é número vira o padrão", () => {
  expect(chatSize(undefined)).toEqual(CHAT_SIZE);
  expect(chatSize({ w: 10, h: 10 })).toEqual(MIN_CHAT_SIZE);
  expect(MIN_CHAT_SIZE.w).toBe(320);
  expect(chatSize({ w: "largo", h: 700.4 } as never)).toEqual({ w: CHAT_SIZE.w, h: 700 });
});

test("fechar guarda o tamanho escolhido, e o cartão fechado no tamanho padrão não ocupa a lista", () => {
  const shown = new Set(["a", "b"]);
  let saved = changeChats({}, ["a", "b"], { open: true }, shown, 1);
  saved = changeChats(saved, ["a"], { w: 500, h: 600 }, shown, 2);
  saved = changeChats(saved, ["a", "b"], { open: false }, shown, 3);
  expect(saved).toEqual({ a: { open: false, w: 500, h: 600, at: 3 } });
  expect(changeChats(saved, ["a"], { w: undefined, h: undefined }, shown, 4)).toEqual({});
});

test("a lista não cresce com as conversas que saíram da tela: ficam as mexidas por último e as que estão nela", () => {
  const old: SavedChats = Object.fromEntries(Array.from({ length: 100 }, (_, i) => [`t${i}`, { open: true, at: i }]));
  const saved = changeChats(old, ["nova"], { open: true }, new Set(["nova", "t0"]), 200);
  expect(Object.keys(saved)).toHaveLength(42);
  expect([saved.t0, saved.t99, saved.nova].every(Boolean)).toBe(true);
  expect(saved.t1).toBeUndefined();
});
