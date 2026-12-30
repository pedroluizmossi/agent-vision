import { expect, test } from "vitest";
import { isAddress, resolveAddress, shortUrl } from "./browser-address";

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
