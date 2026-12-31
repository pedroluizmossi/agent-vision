import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { useDismissedAttention } from "@/lib/dismissed-attention";
import { openInFlow, openInWorld } from "@/lib/live-layout";
import { saveBootTheme } from "@/lib/package-themes";
import { usePersistentState } from "@/hooks/use-persistent-state";

beforeEach(() => localStorage.clear());
afterEach(() => vi.restoreAllMocks());

const full = () => vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => { throw new DOMException("cheio", "QuotaExceededError"); });

test("com o armazenamento cheio, a dispensa vale nesta sessão em vez de voltar", () => {
  localStorage.setItem("av.attention.dismissed", JSON.stringify({ antiga: "failed" }));
  const { result } = renderHook(() => useDismissedAttention());
  full();
  act(() => result.current[1]({ antiga: "failed", nova: "failed" }));
  expect(result.current[0]).toEqual({ antiga: "failed", nova: "failed" });
});

test("com o armazenamento cheio, abrir o Mundo, o fluxo e trocar o tema não quebram", () => {
  full();
  expect(() => { openInWorld(); openInFlow(); saveBootTheme({ id: "x", colors: {} }); }).not.toThrow();
});

test("um valor salvo de outro tipo volta ao padrão", () => {
  const read = (saved: string, initial: unknown) => {
    localStorage.setItem("av.teste", saved);
    return renderHook(() => usePersistentState<unknown>("av.teste", initial)).result.current[0];
  };
  expect(read("{}", [])).toEqual([]);
  expect(read("[1]", { key: "created" })).toEqual({ key: "created" });
  expect(read("null", {})).toEqual({});
  expect(read("1", "texto")).toBe("texto");
  expect(read("quebrado", true)).toBe(true);
  // Sem padrão, não há tipo a conferir.
  expect(read("\"p1\"", null)).toBe("p1");
  expect(read("[1]", [])).toEqual([1]);
});
