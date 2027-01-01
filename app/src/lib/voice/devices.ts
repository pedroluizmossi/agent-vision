/**
 * Limpa a lista de microfones de `enumerateDevices()` para o seletor do ditado.
 *
 * - Tira os atalhos virtuais `default` (já coberto por "Padrão do sistema") e `communications` (duplicata no Windows).
 * - Quando o Chromium/CEF usa o backend ALSA do Linux (`AudioManagerAlsa`), cada placa aparece repetida para vários
 *   plugins PCM (`hw`, `plughw`, `sysdefault`, `front`, `dsnoop`, `usbstream`), sempre no formato `<placa>-<descrição>`
 *   com as descrições fixas da `alsa-lib`. Aqui descartamos plugins que não são entrada (ex.: `USB Stream Output`) e
 *   colapsamos as variantes da mesma entrada para a mais segura (`Default Audio Device` / `plughw` antes de `hw` bruto).
 */

export interface AudioInput {
  value: string;
  label: string;
}

const VIRTUAL_IDS = new Set(["default", "communications"]);

/** Sufixos de plugins ALSA que não servem como microfone (saídas, nulos ou mixagem de saída). */
const ALSA_NON_INPUT = [
  "-USB Stream Output",
  "-Discard all samples (playback) or generate zero samples (capture)",
  "-Direct sample mixing device",
  "-HDMI Audio Output",
  "-IEC958 (S/PDIF) Digital Audio Output",
  "-Rear speakers",
  "-Side speakers",
  "-Center and Subwoofer speakers",
  "-2.1 Surround output to Front and Subwoofer speakers",
  "-4.0 Surround output to Front and Rear speakers",
  "-4.1 Surround output to Front, Rear and Subwoofer speakers",
  "-5.0 Surround output to Front, Center and Rear speakers",
  "-5.1 Surround output to Front, Center, Rear and Subwoofer speakers",
  "-7.1 Surround output to Front, Center, Side, Rear and Woofer speakers",
];

/**
 * Variantes ALSA da mesma entrada física, da melhor à pior para gravação:
 * `sysdefault` (conversão + compartilhamento) > `plughw` (conversão) > `dsnoop` (compartilhamento) > `front` > `hw`.
 */
const ALSA_VARIANTS = [
  "-Default Audio Device",
  "-Hardware device with all software conversions",
  "-Direct sample snooping device",
  "-Front output / input",
  "-Direct hardware device without any conversions",
];

function alsaVariant(label: string): { base: string; rank: number } | null {
  for (let rank = 0; rank < ALSA_VARIANTS.length; rank++) {
    const suffix = ALSA_VARIANTS[rank];
    if (label.endsWith(suffix)) {
      const base = label.slice(0, -suffix.length).trim();
      if (base) return { base, rank };
    }
  }
  return null;
}

export function audioInputOptions(
  found: readonly Pick<MediaDeviceInfo, "kind" | "deviceId" | "label">[],
  fallbackLabel: (index: number) => string,
): AudioInput[] {
  const result: AudioInput[] = [];
  const alsa = new Map<string, { index: number; rank: number }>();

  for (const { kind, deviceId, label } of found) {
    if (kind !== "audioinput" || !deviceId || VIRTUAL_IDS.has(deviceId)) continue;
    const text = label.trim();
    if (ALSA_NON_INPUT.some(suffix => text.endsWith(suffix))) continue;

    const variant = alsaVariant(text);
    if (variant) {
      const existing = alsa.get(variant.base);
      if (existing) {
        if (variant.rank < existing.rank) {
          result[existing.index] = { value: deviceId, label: variant.base };
          existing.rank = variant.rank;
        }
      } else {
        alsa.set(variant.base, { index: result.length, rank: variant.rank });
        result.push({ value: deviceId, label: variant.base });
      }
      continue;
    }

    result.push({ value: deviceId, label: text || fallbackLabel(result.length + 1) });
  }

  return result;
}
