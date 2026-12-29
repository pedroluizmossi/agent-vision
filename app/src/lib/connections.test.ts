import { expect, test } from "vitest";
import { formatEnv, joinCommand, parseEnv, resolveLayers, splitCommand } from "@/lib/connections";

test("divide e junta comandos como o shell, sem expandir nada", () => {
  expect(splitCommand(`npx -y "@empresa/mcp server" 'a b' c\\ d $HOME`)).toEqual(["npx", "-y", "@empresa/mcp server", "a b", "c d", "$HOME"]);
  expect(splitCommand(`  pass   show   jira  `)).toEqual(["pass", "show", "jira"]);
  expect(splitCommand(`echo ""`)).toEqual(["echo", ""]);
  for (const argv of [["npx", "-y", "@x/mcp"], ["sh", "-c", "echo 'oi'"], ["a b", ""], ["$HOME"]]) {
    expect(splitCommand(joinCommand(argv))).toEqual(argv);
  }
});

test("variáveis em CHAVE=valor por linha", () => {
  expect(parseEnv("LOG=info\nsem igual\n=x\nURL=a=b\n")).toEqual({ LOG: "info", URL: "a=b" });
  expect(formatEnv({ A: "1", B: "2" })).toBe("A=1\nB=2");
});

test("camadas na ordem do daemon, sem repetir e só o que existe", () => {
  expect(resolveLayers(["docs"], ["jira", "docs"], ["linear", "sumiu"], ["docs", "jira", "linear"])).toEqual(["docs", "jira", "linear"]);
});

test("a barra do caminho do Windows fica, solta ou entre aspas, e só escapa espaço e aspas", () => {
  expect(splitCommand(String.raw`C:\tools\mcp.exe --dir D:\dados`)).toEqual([String.raw`C:\tools\mcp.exe`, "--dir", String.raw`D:\dados`]);
  expect(splitCommand(String.raw`"C:\Program Files\x\y.exe" "diz \"oi\"" \\servidor\p`)).toEqual([String.raw`C:\Program Files\x\y.exe`, 'diz "oi"', String.raw`\\servidor\p`]);
  for (const argv of [[String.raw`C:\Program Files\x\y.exe`, "--x"], [String.raw`c\ d`], ['diz "oi"', "d'água"]]) {
    expect(splitCommand(joinCommand(argv))).toEqual(argv);
  }
});
