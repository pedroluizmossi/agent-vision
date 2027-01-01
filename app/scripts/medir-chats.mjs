// Mede o Canvas do Ao vivo com vários chats abertos recebendo texto: quadros por segundo, arrastar, zoom e digitar.
// Sobe um daemon, uma CLI falsa e um Chrome só para isso, em pasta e portas próprias, e apaga tudo no fim. Fora do CI: os números
// são da máquina. Compare sempre duas versões na mesma máquina, com ela parada.
//
//   cargo build -p av && cd app
//   node scripts/medir-chats.mjs                         # 1, 5, 10 e 20 chats, conversas curtas e longas
//   node scripts/medir-chats.mjs --chats 10 --longas     # um caso só (--curtas, --longas)
//   node scripts/medir-chats.mjs --linhas 0             # sem linhas entre equipes no desenho
//   node scripts/medir-chats.mjs --dist /tmp/antes       # um build pronto, para comparar com outra versão
//
// CHROME aponta o navegador, se ele não estiver no lugar de costume.
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { randomUUID } from "node:crypto";
import { createInterface } from "node:readline";

const SELF = fileURLToPath(import.meta.url);
const APP = path.resolve(path.dirname(SELF), "..");
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

// ---------------------------------------------------------------- a CLI falsa: o formato do Claude Code, com a sessão viva
const TEXTS = [
  "Li os arquivos do carrinho e o cálculo do frete está em dois lugares: no **resumo do pedido** e na página de pagamento. Os dois arredondam de um jeito diferente.",
  "Vou juntar os dois numa função só. Assim o valor que a pessoa vê no carrinho é o mesmo que vai para a cobrança, com o desconto já aplicado.",
  "O que muda:\n\n- o frete passa a ser calculado uma vez;\n- o arredondamento usa duas casas;\n- o teste antigo cobre `calcularFrete` com CEP vazio.",
  "Exemplo do resultado:\n\n```ts\nexport function calcularFrete(peso: number, cep: string) {\n  if (!cep) return 0;\n  return Math.round(peso * TABELA[regiao(cep)] * 100) / 100;\n}\n```",
  "Os testes do carrinho passaram. Falta conferir o caso em que o cupom zera o valor dos produtos, porque ali o frete ainda é cobrado.",
];

const NOTICE = "Avise as conversas";

/** `history` passos de uma vez, para a conversa já ter tamanho, e depois texto aos pedaços até o fim da medição. */
async function fakeCli(history, args) {
  if (args.includes("--version")) return console.log("2.1.334 (Claude Code)");
  if (args[0] === "auth") return console.log(JSON.stringify({ loggedIn: true, authMethod: "claude.ai", subscriptionType: "max" }));
  if (!args.includes("-p")) return;
  /** Chama uma ferramenta do agent-vision, como a CLI faria. */
  const call = async (name, input) => {
    const [{ url, headers = {} }] = Object.values(JSON.parse(args[args.indexOf("--mcp-config") + 1]).mcpServers);
    const head = { "content-type": "application/json", accept: "application/json, text/event-stream" };
    for (const [key, value] of Object.entries(headers)) head[key] = value.replace(/\$\{?(\w+)\}?/g, (_, variable) => process.env[variable] ?? "");
    for (const [method, params] of [["initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "medir", version: "1" } }], ["tools/call", { name, arguments: input }]]) {
      const response = await fetch(url, { method: "POST", headers: head, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }) });
      head["mcp-session-id"] = response.headers.get("mcp-session-id") ?? head["mcp-session-id"] ?? "";
      await response.text();
    }
  };
  const session_id = args.includes("--resume") ? args[args.indexOf("--resume") + 1] : randomUUID();
  const out = (frame) => process.stdout.write(JSON.stringify({ session_id, uuid: randomUUID(), ...frame }) + "\n");
  const usage = { input_tokens: 1200, output_tokens: 300, cache_read_input_tokens: 18000, cache_creation_input_tokens: 900 };
  const message = (content) => out({ type: "assistant", parent_tool_use_id: null, message: { model: "claude-sonnet-5-6", id: "msg_" + randomUUID().slice(0, 8), type: "message", role: "assistant", content, stop_reason: null, usage } });
  const stream = (event) => out({ type: "stream_event", parent_tool_use_id: null, event });
  const say = async (text, fast) => {
    stream({ type: "message_start", message: { model: "claude-sonnet-5-6", id: "msg_x", type: "message", role: "assistant", content: [], usage } });
    stream({ type: "content_block_start", index: 0, content_block: { type: "text", text: "" } });
    for (let i = 0; i < text.length; i += 10) {
      stream({ type: "content_block_delta", index: 0, delta: { type: "text_delta", text: text.slice(i, i + 10) } });
      if (!fast) await sleep(50);
    }
    message([{ type: "text", text }]);
    stream({ type: "content_block_stop", index: 0 });
    stream({ type: "message_stop" });
  };
  let writing = false;
  for await (const line of createInterface({ input: process.stdin })) {
    const frame = JSON.parse(line);
    if (frame.type === "control_request") {
      out({ type: "control_response", response: { subtype: "success", request_id: frame.request_id, response: {} } });
      continue;
    }
    if (frame.type !== "user") continue;
    const id = frame.uuid ?? randomUUID();
    out({ type: "system", subtype: "init", cwd: process.cwd(), model: "claude-sonnet-5-6", permissionMode: "default", tools: [], mcp_servers: [], claude_code_version: "2.1.334" });
    out({ type: "command_lifecycle", command_uuid: id, state: "started" });
    out({ type: "user", message: frame.message, uuid: id, isReplay: true, parent_tool_use_id: null });
    // O recado que chega no meio do turno só aparece na conversa: a escrita é uma por agent.
    if (writing) {
      out({ type: "command_lifecycle", command_uuid: id, state: "completed" });
      continue;
    }
    writing = true;
    void (async () => {
      const text = JSON.stringify(frame.message.content);
      // O assistente, que escreve às outras conversas: cada recado é uma linha entre equipes no desenho.
      if (text.includes(NOTICE)) {
        for (const [task] of text.matchAll(/[0-9a-f]{8}-[0-9a-f-]{27}/g)) await call("task_message", { id: task, text: "O frete agora vem do CEP." });
        return out({ type: "result", subtype: "success", is_error: false, duration_ms: 1000, duration_api_ms: 900, num_turns: 1, result: "Avisei.", total_cost_usd: 0, usage, stop_reason: "end_turn" });
      }
      for (let step = [...text].reduce((sum, char) => sum + char.charCodeAt(0), 0), done = 0; ; step += 1, done += 1) {
        const fast = done < history;
        await say(TEXTS[step % 5] + "\n\n" + TEXTS[(step + 1) % 5], fast);
        const tool = "toolu_" + randomUUID().slice(0, 10);
        message([{ type: "tool_use", id: tool, name: "Bash", input: { command: ["pnpm test carrinho", "git diff --stat", "rg -n calcularFrete src"][step % 3], description: "Conferir" } }]);
        await sleep(fast ? 200 : 1500);
        out({ type: "user", parent_tool_use_id: null, message: { role: "user", content: [{ type: "tool_result", tool_use_id: tool, content: "ok\n12 testes passaram" }] } });
      }
    })();
  }
  process.exit(0);
}

if (process.argv[2] === "--cli") {
  await fakeCli(Number(process.argv[3]), process.argv.slice(4));
  process.exit(0);
}

// ---------------------------------------------------------------- o ambiente
const args = process.argv.slice(2);
const option = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : undefined);
const counts = (option("--chats") ?? "1,5,10,20").split(",").map(Number);
// Cerca de 350 e de 1.100 elementos por conversa.
const sizes = [["curtas", 4], ["longas", 28]].filter(([name]) => args.includes("--" + name) || !(args.includes("--curtas") || args.includes("--longas")));
const TASKS = 20;
// Linhas entre equipes: recados do assistente a estas conversas, espalhadas pelo desenho.
const LINES = Number(option("--linhas") ?? 8);
const chrome = [process.env.CHROME, "/opt/google/chrome/chrome", "/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser"].find((file) => file && existsSync(file));
const av = path.join(process.env.CARGO_TARGET_DIR ?? path.resolve(APP, "../target"), "debug/av");
if (!chrome) throw new Error("Chrome não encontrado: aponte em CHROME");
if (!existsSync(av)) throw new Error("Falta o daemon: cargo build -p av");

const root = mkdtempSync(path.join(tmpdir(), "av-medir-"));
const running = new Set();
const start = (command, list, options = {}) => {
  const child = spawn(command, list, { stdio: "ignore", ...options });
  running.add(child);
  child.on("exit", () => running.delete(child));
  return child;
};
const stop = async (child) => {
  if (!running.has(child)) return;
  const over = new Promise((done) => child.on("exit", done));
  child.kill();
  await Promise.race([over, sleep(8000).then(() => child.kill("SIGKILL"))]);
};
const freePort = () => new Promise((done) => {
  const server = createServer().listen(0, "127.0.0.1", () => { const { port } = server.address(); server.close(() => done(port)); });
});
const waitFor = async (what, test) => {
  for (let i = 0; i < 120; i += 1) {
    if (await test().catch(() => false)) return;
    await sleep(250);
  }
  throw new Error(what + " não respondeu");
};

const [daemonPort, webPort, debugPort] = [await freePort(), await freePort(), await freePort()];
const web = "http://127.0.0.1:" + webPort;
const api = async (method, route, body) => {
  const response = await fetch(web + "/api" + route, { method, headers: { "content-type": "application/json" }, body: body && JSON.stringify(body) });
  if (!response.ok) throw new Error(method + " " + route + ": " + response.status + " " + (await response.text()));
  return response.json();
};
const project = path.join(root, "loja");
const data = path.join(root, "data");

let daemon;
/** Banco novo e as tarefas todas escrevendo, com `history` passos de conversa cada. */
async function seed(history) {
  if (daemon) await stop(daemon);
  rmSync(data, { recursive: true, force: true });
  mkdirSync(data, { recursive: true });
  const cli = path.join(root, "claude");
  writeFileSync(cli, "#!/bin/sh\nexec '" + process.execPath + "' '" + SELF + "' --cli " + history + " \"$@\"\n", { mode: 0o755 });
  const missing = Object.fromEntries(["CODEX", "OMP", "AGY", "GH", "AZ"].map((name) => ["AV_" + name + "_BIN", "/nao/existe"]));
  daemon = start(av, ["daemon"], { env: {
    PATH: "/usr/bin:/bin", HOME: root, XDG_DATA_HOME: path.join(root, "share"), XDG_CONFIG_HOME: path.join(root, "config"), XDG_CACHE_HOME: path.join(root, "cache"),
    AV_ADDR: "127.0.0.1:" + daemonPort, AV_DB: path.join(data, "av.db"), AV_CLAUDE_BIN: cli, AV_LIVE_SESSIONS: "40", AV_SCHEDULES: "0",
    AV_UPDATE_URL: "http://127.0.0.1:9/", AV_STORE_URL: "http://127.0.0.1:9/", AV_ALLOWED_ORIGINS: web, ...missing,
  } });
  await waitFor("O daemon", async () => (await fetch(web + "/api/system")).ok);
  await api("POST", "/projects", { name: "Loja", path: project });
  const ids = [];
  for (let i = 1; i <= TASKS; i += 1) ids.push((await api("POST", "/tasks", { agent: "claude_code", prompt: "Parte " + i + " da loja.", cwd: project, autonomy: "full", model: "sonnet" })).id);
  if (LINES > 0) {
    const told = ids.filter((_, i) => i % Math.max(1, Math.floor(TASKS / LINES)) === 0).slice(0, LINES);
    const assistant = await api("POST", "/tasks", { agent: "claude_code", prompt: NOTICE + " " + told.join(" "), cwd: project, autonomy: "full", model: "sonnet", meta: { "assistant.role": "conversation" } });
    const asked = async () => (await api("GET", "/tasks/" + assistant.id + "/assistant/actions")).filter(({ state }) => state === "pending");
    await waitFor("O assistente", async () => (await asked()).length === told.length);
    for (const { id } of await asked()) await api("POST", "/tasks/" + assistant.id + "/assistant/actions/" + id, { approve: true });
  }
  await sleep(8000 + history * 450);
  return ids;
}

/** Uma aba do Chrome pelo protocolo de depuração. */
async function openPage() {
  const list = await (await fetch("http://127.0.0.1:" + debugPort + "/json")).json();
  const socket = new WebSocket(list.find((target) => target.type === "page").webSocketDebuggerUrl);
  await new Promise((done) => { socket.onopen = done; });
  const waiting = new Map();
  let last = 0;
  socket.onmessage = ({ data: text }) => {
    const { id, result, error } = JSON.parse(text);
    if (!id) return;
    const [done, fail] = waiting.get(id);
    waiting.delete(id);
    if (error) fail(new Error(error.message)); else done(result);
  };
  const send = (method, params = {}) => new Promise((done, fail) => { waiting.set(++last, [done, fail]); socket.send(JSON.stringify({ id: last, method, params })); });
  const run = async (fn, ...list) => {
    const { result, exceptionDetails } = await send("Runtime.evaluate", { expression: "(" + fn + ")(" + list.map((arg) => JSON.stringify(arg)).join(",") + ")", awaitPromise: true, returnByValue: true });
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description);
    return result.value;
  };
  const mouse = (type, x, y, more = {}) => send("Input.dispatchMouseEvent", { type, x, y, button: "none", ...more });
  await send("Page.enable");
  await send("Performance.enable");
  return { send, run, mouse, close: () => socket.close() };
}

const CHAT = 'section[aria-label^="Conversa: "]';

/** Conta os quadros enquanto `work` corre. */
async function frames(page, work) {
  await page.run(() => {
    const probe = window.__probe = { frames: 0, start: performance.now(), gaps: [], last: performance.now() };
    const tick = () => {
      if (window.__probe !== probe) return;
      const now = performance.now();
      probe.gaps.push(now - probe.last);
      probe.last = now;
      probe.frames += 1;
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
  await work();
  return page.run(() => {
    const { frames, start, gaps } = window.__probe;
    window.__probe = null;
    gaps.sort((a, b) => a - b);
    return { fps: +(frames / (performance.now() - start) * 1000).toFixed(1), p95: Math.round(gaps[Math.floor(gaps.length * 0.95)]) };
  });
}

async function measure(page, ids, open) {
  await page.send("Page.navigate", { url: "about:blank" });
  await page.send("Emulation.setDeviceMetricsOverride", { width: 1600, height: 1000, deviceScaleFactor: 1, mobile: false });
  const saved = {
    "av.settings": { language: "pt-BR", theme: "dark" }, "av.setup": { done: true, dismissed: true }, "av.live.layout": "canvas",
    "av.live.chats": Object.fromEntries(ids.slice(0, open).map((id) => [id, { open: true, at: 1 }])),
  };
  const { identifier } = await page.send("Page.addScriptToEvaluateOnNewDocument", {
    source: "if (location.protocol === 'http:') { localStorage.clear(); for (const [key, value] of Object.entries(" + JSON.stringify(saved) + ")) localStorage.setItem(key, JSON.stringify(value)); }",
  });
  await page.send("Page.navigate", { url: web + "/#/live" });
  await waitFor("O Canvas", () => page.run((chat, open) => {
    const chats = [...document.querySelectorAll(chat)];
    return chats.length === open && chats.every((el) => el.querySelectorAll("*").length > 150);
  }, CHAT, open));
  await waitFor("As linhas entre equipes", () => page.run((lines) => document.querySelectorAll(".react-flow__edge title").length === lines, LINES));
  await page.send("Page.removeScriptToEvaluateOnNewDocument", { identifier });
  await sleep(4000);
  const elements = await page.run((chat) => { const all = [...document.querySelectorAll(chat)]; return Math.round(all.reduce((sum, el) => sum + el.querySelectorAll("*").length, 0) / all.length); }, CHAT);
  const metrics = async () => Object.fromEntries((await page.send("Performance.getMetrics")).metrics.map(({ name, value }) => [name, value]));
  await page.send("HeapProfiler.collectGarbage");
  const before = await metrics();
  const reading = await frames(page, () => sleep(8000));
  const after = await metrics();

  const card = await page.run(() => {
    const box = [...document.querySelectorAll(".react-flow__node-agent")].map((el) => el.getBoundingClientRect()).find((r) => r.x > 420 && r.y > 120 && r.x < 1300 && r.y < 700);
    return box && { x: box.x + box.width * 0.35, y: box.y + Math.min(8, box.height * 0.06) };
  });
  if (!card) throw new Error("nenhum cartão ao alcance para arrastar");
  await page.mouse("mouseMoved", card.x, card.y);
  await page.mouse("mousePressed", card.x, card.y, { button: "left", buttons: 1, clickCount: 1 });
  const dragging = await frames(page, async () => {
    for (let i = 1, until = Date.now() + 4000; Date.now() < until; i += 1) {
      await page.mouse("mouseMoved", card.x + 80 * Math.sin(i / 12), card.y + 60 * Math.sin(i / 9), { button: "left", buttons: 1 });
      await sleep(12);
    }
  });
  await page.mouse("mouseReleased", card.x, card.y, { button: "left", clickCount: 1 });

  const zooming = await frames(page, async () => {
    for (let i = 1, until = Date.now() + 4000; Date.now() < until; i += 1) {
      await page.mouse("mouseWheel", 500, 820, { deltaX: 0, deltaY: i % 40 < 20 ? -40 : 40 });
      await sleep(12);
    }
  });

  await page.run((chat) => {
    const field = document.querySelector(chat + " .av-message-box textarea");
    field.focus({ preventScroll: true });
    window.__keys = [];
    field.addEventListener("input", ({ timeStamp }) => requestAnimationFrame(() => setTimeout(() => window.__keys.push(performance.now() - timeStamp))));
  }, CHAT);
  for (const char of "o frete muda quando troco o endereco") {
    await page.send("Input.dispatchKeyEvent", { type: "keyDown", key: char, text: char });
    await page.send("Input.dispatchKeyEvent", { type: "keyUp", key: char });
    await sleep(60);
  }
  await sleep(800);
  const typing = await page.run(() => { const keys = window.__keys.sort((a, b) => a - b); return { median: Math.round(keys[keys.length >> 1]), p95: Math.round(keys[Math.floor(keys.length * 0.95)]) }; });
  const busy = Math.round((after.TaskDuration - before.TaskDuration) / (after.Timestamp - before.Timestamp) * 100);
  return { elements, busy, heap: Math.round(before.JSHeapUsedSize / 1e6), reading, dragging, zooming, typing };
}

const cleanUp = async () => {
  await Promise.all([...running].map(stop));
  rmSync(root, { recursive: true, force: true, maxRetries: 5 });
};
for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => void cleanUp().then(() => process.exit(1)));

try {
  mkdirSync(project, { recursive: true });
  writeFileSync(path.join(project, "LEIA.md"), "Projeto de teste\n");
  const git = (...list) => execFileSync("git", ["-c", "user.name=Teste", "-c", "user.email=teste@example.com", ...list], { cwd: project, stdio: "ignore" });
  git("init", "-b", "master"); git("add", "."); git("commit", "-m", "inicio");
  const vite = path.join(APP, "node_modules/.bin/vite");
  const dist = option("--dist") ?? path.join(root, "dist");
  if (!option("--dist")) execFileSync(vite, ["build", "--outDir", dist], { cwd: APP, stdio: "ignore" });
  start(vite, ["preview", "--outDir", path.resolve(dist), "--host", "127.0.0.1", "--port", String(webPort), "--strictPort", "--bypass-lock"], {
    // Um `pnpm dev` aberto na mesma pasta não atrapalha: aqui só se servem arquivos prontos.
    cwd: APP, env: { ...process.env, VITE_AV_ADDR: "127.0.0.1:" + daemonPort, AV_DB: path.join(data, "av.db") },
  });
  start(chrome, ["--headless=new", "--remote-debugging-port=" + debugPort, "--user-data-dir=" + path.join(root, "chrome"), "--no-first-run", "--no-default-browser-check",
    "--window-size=1600,1000", "--enable-gpu", "--ignore-gpu-blocklist", "--use-angle=vulkan", "--disable-background-timer-throttling", "about:blank"]);
  await waitFor("O Chrome", async () => (await fetch("http://127.0.0.1:" + debugPort + "/json")).ok);
  const page = await openPage();
  console.log("| Conversas | Chats | Elementos por chat | fps (p95 do quadro) | CPU | Memória JS | Arrastar | Zoom | Digitar: mediana / p95 |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- |");
  for (const [name, history] of sizes) for (const open of counts) {
    const ids = await seed(history);
    const { elements, busy, heap, reading, dragging, zooming, typing } = await measure(page, ids, open);
    console.log("| " + [name, open, elements, reading.fps + " (" + reading.p95 + " ms)", busy + "%", heap + " MB", dragging.fps + " fps", zooming.fps + " fps", typing.median + " / " + typing.p95 + " ms"].join(" | ") + " |");
  }
  page.close();
} finally {
  await cleanUp();
}
