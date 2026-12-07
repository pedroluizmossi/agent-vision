import { expect, test } from "vitest";
import { placeByTime } from "./transcript-extras";

const at = (iso: string) => new Date(iso);

test("cada item entra depois da última mensagem criada até o horário dele", () => {
  const times = [at("2026-12-06T10:00:00Z"), at("2026-12-06T10:05:00Z"), at("2026-12-06T10:10:00Z")];
  const placed = placeByTime(times, [
    { at: "2026-12-06T10:07:00Z", id: "b" },
    { at: "2026-12-06T10:01:00Z", id: "a" },
    { at: "2026-12-06T10:12:00Z", id: "c" },
  ]);
  expect(placed.get(0)?.map((i) => i.id)).toEqual(["a"]);
  expect(placed.get(1)?.map((i) => i.id)).toEqual(["b"]);
  expect(placed.get(2)?.map((i) => i.id)).toEqual(["c"]);
});

test("antes da primeira mensagem o item fica no começo, e vários no mesmo lugar seguem o horário", () => {
  const times = [at("2026-12-06T10:00:00Z")];
  const placed = placeByTime(times, [
    { at: "2026-12-06T09:00:00Z", id: "antes" },
    { at: "2026-12-06T10:02:00Z", id: "segundo" },
    { at: "2026-12-06T10:01:00Z", id: "primeiro" },
  ]);
  expect(placed.get(-1)?.map((i) => i.id)).toEqual(["antes"]);
  expect(placed.get(0)?.map((i) => i.id)).toEqual(["primeiro", "segundo"]);
});

test("mensagem sem horário fica com o da anterior; no mesmo instante o item vem depois", () => {
  const times = [at("2026-12-06T10:00:00Z"), undefined, at("2026-12-06T10:10:00Z")];
  const placed = placeByTime(times, [{ at: "2026-12-06T10:00:00Z", id: "x" }]);
  expect(placed.get(1)?.map((i) => i.id)).toEqual(["x"]);
  expect(placeByTime(times, []).size).toBe(0);
});
