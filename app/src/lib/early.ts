// O que `public/boot.js` adiantou enquanto o código do app carregava: o token, o WebSocket e as primeiras respostas do daemon.
//
// Cada resposta serve uma vez, ao primeiro pedido igual. O que ninguém pediu na abertura é descartado (`dropEarly`): dali em diante
// estaria velho.

interface Early {
  token: Promise<string> | null;
  socket: WebSocket | null;
  /** O app já conecta por conta própria: o `boot.js` que ainda espera o daemon não abre outra. */
  taken: boolean;
  /** O que o daemon mandou antes de o app ouvir. */
  messages: MessageEvent<string>[];
  responses: Record<string, Promise<Response>>;
}

const early = () => (window as Window & { __AV_EARLY__?: Early }).__AV_EARLY__;

/** O token já pedido ao shell; `undefined` se ninguém o adiantou. */
export const earlyToken = () => early()?.token ?? undefined;

export function takeEarlyResponse(path: string): Promise<Response> | undefined {
  const responses = early()?.responses;
  const response = responses?.[path];
  if (response) delete responses![path];
  return response;
}

/** A conexão adiantada, se ainda serve. `messages` só importa quando ela já abriu. */
export function takeEarlySocket(): { socket: WebSocket; messages: MessageEvent<string>[] } | undefined {
  const opened = early();
  if (!opened) return undefined;
  const { socket } = opened;
  opened.taken = true;
  opened.socket = null;
  if (!socket) return undefined;
  // 0 = CONNECTING, 1 = OPEN.
  return socket.readyState <= 1 ? { socket, messages: opened.messages } : undefined;
}

export function dropEarly() {
  const opened = early();
  if (opened) opened.responses = {};
}

/** Se `public/boot.js` conseguiu falar com o daemon antes de o app montar. */
export const hasEarly = () => Object.keys(early()?.responses ?? {}).length > 0;
