import { expect, test } from "vitest";
import { addressParts, isAddress, resolveAddress, shortUrl } from "./browser-address";

test("um endereço vai como está, e o resto vira busca", () => {
  for (const address of ["https://a.com/x y", "localhost", "localhost:3000/a?b", "127.0.0.1:8080", "[::1]:80", "a.com", "sub.a.com.br/x", "app.localhost", "servidor:9000", "about:blank", "ação.com"]) {
    expect(isAddress(address), address).toBe(true);
  }
  for (const text of ["react hooks", "react", "o que é a.com", "javascript:alert(1)", "file:///etc/passwd", "eu@a.com", "3.14", "https://", ""]) {
    expect(isAddress(text), text).toBe(false);
  }
  expect(resolveAddress(" localhost:3000 ", "google")).toBe("localhost:3000");
  expect(resolveAddress("c# & afins", "duckduckgo")).toBe("https://duckduckgo.com/?q=c%23%20%26%20afins");
  expect(shortUrl("https://www.a.com/")).toBe("a.com");
});

test("parado, o endereço destaca o site, e o http de um site de fora continua à vista", () => {
  expect(addressParts("https://claude.ai/code/x?a=1#b")).toEqual({ before: "", host: "claude.ai", after: "/code/x?a=1#b" });
  expect(addressParts("http://localhost:4321/")).toEqual({ before: "", host: "localhost:4321", after: "" });
  expect(addressParts("http://a.com/x")).toEqual({ before: "http://", host: "a.com", after: "/x" });
  // O que vem antes do "@" não é o site, e não pode parecer que é.
  expect(addressParts("https://google.com@fora.com/")).toEqual({ before: "", host: "fora.com", after: "" });
  for (const other of ["", "about:blank", "localhost:3000"]) expect(addressParts(other), other).toBeNull();
});
