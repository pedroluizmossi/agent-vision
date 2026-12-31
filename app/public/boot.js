// Adianta a conversa com o daemon enquanto o código do app ainda carrega: pega o token, abre o WebSocket e pede o que a
// casca e a tela inicial leem. O app recolhe tudo em `src/lib/early.ts`. Só no desktop, e nada é guardado em disco.
//
// - O WebSocket abre antes dos pedidos: uma mudança que chega no meio fica em `messages`, e o app não relê tudo ao conectar.
// - O daemon é outro processo e pode estar abrindo junto com a janela: `daemon_embedded` só responde quando ele atende. Se o app montar
//   antes disso, a conexão e os pedidos são os dele.
// - A página fica transparente (`data-av-opening`) até `src/lib/opening.ts` a mostrar.
//
// É um arquivo à parte e não é módulo pelos mesmos motivos do `appearance.js`. `early.agent.test.tsx` confere os caminhos com os do app.
(function () {
  var desktop = window.__TAURI__;
  if (!desktop) return;
  var ADDRESS = "127.0.0.1:7317";
  var PATHS = [
    "/projects",
    "/tasks/dashboard",
    "/tasks?limit=50",
    "/tasks?limit=30&chat=true&chat_kind=panel&roots=true",
    "/tasks?limit=200&chat=true&chat_kind=panel&roots=false",
    "/tasks/counts?roots=true&chat=all&chat_kind=panel",
    "/approvals",
    "/work",
    "/workspaces",
    "/agents",
    "/presets",
    "/plugins",
    "/packages",
    "/providers",
    "/run-defaults",
    "/labels",
    "/sessions",
    "/terminals",
    "/services",
    "/jobs",
  ];
  var early = { token: null, socket: null, taken: false, messages: [], responses: {} };
  window.__AV_EARLY__ = early;
  document.documentElement.setAttribute("data-av-opening", "");
  // Se o app nem chegar a montar, a tela não fica escondida.
  setTimeout(function () {
    document.documentElement.removeAttribute("data-av-opening");
    var lines = document.querySelector(".av-opening");
    if (lines) lines.remove();
  }, 3000);
  // As linhas da interface se desenham enquanto o app carrega, onde ele as mediu da última vez (`src/lib/opening-lines.ts`). O movimento
  // é do CSS e só usa `transform`: a página passa boa parte desse tempo ocupada, e outro tipo de animação travaria.
  var draw = function () {
    try {
      var saved = JSON.parse(localStorage.getItem("av.opening") || "null");
      if (!Array.isArray(saved)) return;
      var layer = document.createElement("div");
      layer.className = "av-opening";
      layer.setAttribute("aria-hidden", "true");
      saved.slice(0, 16).forEach(function (line, order) {
        var area = document.createElement("div");
        var edge = document.createElement("div");
        [["left", "width", "right"], ["top", "height", "bottom"]].forEach(function (names, i) {
          names.forEach(function (name, j) {
            var value = (i ? line.y : line.x)[j];
            if (typeof value === "number") area.style[name] = value + "px";
          });
        });
        if (line.y[1] === null && line.x[1] !== null) area.setAttribute("data-down", "");
        area.style.setProperty("--av-order", String(order));
        edge.style.borderWidth = line.border.map(function (side) { return Number(side) + "px"; }).join(" ");
        edge.style.borderRadius = Number(line.radius) + "px";
        area.appendChild(edge);
        layer.appendChild(area);
      });
      document.body.appendChild(layer);
    } catch {
      // Medidas ilegíveis: a abertura fica só com a cor do tema.
    }
  };
  // A janela nasce escondida (`look.rs`) e aparece com o CSS na mão. `interactive` vem depois de ler o HTML e antes dos módulos.
  var ready = function () { desktop.core.invoke("page_ready").catch(function () {}); };
  document.addEventListener("readystatechange", function () {
    draw();
    var sheet = document.querySelector('link[rel="stylesheet"]');
    if (!sheet || sheet.sheet) ready();
    else sheet.addEventListener("load", ready);
  }, { once: true });
  early.token = desktop.core.invoke("daemon_token");
  Promise.all([early.token, desktop.core.invoke("daemon_embedded")]).then(function (answers) {
    if (early.taken) return;
    var token = answers[0];
    var socket = new WebSocket("ws://" + ADDRESS + "/api/ws", ["av.v1", "av.token." + token]);
    early.socket = socket;
    socket.onmessage = function (message) { early.messages.push(message); };
    socket.onopen = function () {
      PATHS.forEach(function (path) {
        var response = fetch("http://" + ADDRESS + "/api" + path, { headers: { Authorization: "Bearer " + token } });
        // Quem recolhe trata a falha; sem ninguém, ela não é um erro da página.
        response.catch(function () {});
        early.responses[path] = response;
      });
    };
  }, function () {});
})();
