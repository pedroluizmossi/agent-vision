// Leitura da duração de GIFs animados para tocar algumas vezes e pausar sem pesar no app desktop.

export interface GifInfo {
  animated: boolean;
  frames: number;
  /** Duração de um ciclo completo, em ms. */
  loopMs: number;
}

/** Limites do tempo de reprodução automática (ms): o bastante para notar o movimento, sem ficar repintando sem fim. */
const MIN_PLAY_MS = 3_000;
const MAX_PLAY_MS = 12_000;
const FALLBACK_PLAY_MS = 5_000;
/** Quantas voltas o GIF toca antes de congelar no quadro estático. */
export const DEFAULT_GIF_LOOPS = 2;

/**
 * Confere se o arquivo pode ser um GIF. Com `blob.type` preenchido (como o daemon devolve, pelos bytes),
 * só `image/gif` entra; sem tipo, cai na extensão do nome ou da URL.
 */
export function isGifBlob(blob: Blob | null | undefined, hint?: string): boolean {
  const mime = blob?.type.trim().toLowerCase();
  if (mime) return mime === "image/gif";
  return !!hint && /\.gif(?:$|[?#])/i.test(hint);
}

/** Pula sub-blocos de dados de um GIF até o terminador `0x00`. */
function skipSubBlocks(bytes: Uint8Array, offset: number): number {
  let i = offset;
  while (i < bytes.length) {
    const size = bytes[i++]!;
    if (size === 0) return i;
    i += size;
  }
  return bytes.length;
}

/**
 * Lê cabeçalho, quadros e tempos de um GIF (87a ou 89a) sem decodificar pixels.
 * Devolve `null` quando os bytes não são um GIF válido.
 */
export function parseGif(bytes: Uint8Array): GifInfo | null {
  if (bytes.length < 13) return null;
  // Assinatura `GIF87a` ou `GIF89a`.
  if (
    bytes[0] !== 0x47 || bytes[1] !== 0x49 || bytes[2] !== 0x46 || bytes[3] !== 0x38
    || (bytes[4] !== 0x37 && bytes[4] !== 0x39) || bytes[5] !== 0x61
  ) {
    return null;
  }
  const packed = bytes[10]!;
  let i = 13;
  if (packed & 0x80) {
    i += 3 * (1 << ((packed & 0x07) + 1));
  }

  let frames = 0;
  let loopMs = 0;
  let pendingDelayMs: number | null = null;

  while (i < bytes.length) {
    const block = bytes[i++]!;
    if (block === 0x3b) break; // Trailer
    if (block === 0x21) {
      // Extensão
      if (i >= bytes.length) break;
      const label = bytes[i++]!;
      if (label === 0xf9 && i + 5 < bytes.length && bytes[i] === 4) {
        // Graphic Control Extension: atraso em centésimos de segundo (uint16 LE).
        const cs = bytes[i + 2]! | (bytes[i + 3]! << 8);
        // Regra dos navegadores (HTML/Chromium): atraso 0 ou 10 ms vira 100 ms.
        pendingDelayMs = (cs <= 1 ? 10 : cs) * 10;
      }
      i = skipSubBlocks(bytes, i);
      continue;
    }
    if (block === 0x2c) {
      // Descritor de imagem (9 bytes + tabela local opcional + LZW).
      if (i + 9 > bytes.length) break;
      const imgPacked = bytes[i + 8]!;
      i += 9;
      if (imgPacked & 0x80) {
        i += 3 * (1 << ((imgPacked & 0x07) + 1));
      }
      if (i >= bytes.length) break;
      i += 1; // LZW minimum code size
      i = skipSubBlocks(bytes, i);
      frames += 1;
      loopMs += pendingDelayMs ?? 100;
      pendingDelayMs = null;
      continue;
    }
    // Bloco desconhecido ou truncado: encerra com o que já leu.
    break;
  }

  if (frames === 0) return null;
  return { animated: frames > 1, frames, loopMs };
}

/** Tempo em ms para o GIF tocar algumas voltas antes de pausar. */
export function gifPlayDurationMs(info: GifInfo | null, loops = DEFAULT_GIF_LOOPS): number {
  if (!info || !info.animated || info.loopMs <= 0) return FALLBACK_PLAY_MS;
  return Math.min(MAX_PLAY_MS, Math.max(MIN_PLAY_MS, info.loopMs * loops));
}
