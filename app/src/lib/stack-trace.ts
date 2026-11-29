import type { ProfileInfo } from "@/api";

/**
 * Linhas de stack trace no log de um serviço. O padrão vem de cada perfil de linguagem do daemon
 * (`GET /service-profiles`): expressão regular com os grupos `symbol`, `file` e `line`. Aqui só se
 * acha o trecho; quem resolve o arquivo é o daemon (`resolveSource`).
 */
export interface FramePattern {
  profile: string;
  regex: RegExp;
}

export interface StackFrame {
  profile: string;
  symbol: string;
  file: string;
  line: number | null;
  /** Posição do trecho na linha (índices de caractere, `end` exclusivo). */
  start: number;
  end: number;
}

/** Compila os padrões dos perfis; um padrão que não compila é ignorado. */
export function framePatterns(profiles: ProfileInfo[] | undefined): FramePattern[] {
  return (profiles ?? []).flatMap((profile) => {
    if (!profile.stack_frame) return [];
    try {
      return [{ profile: profile.id, regex: new RegExp(profile.stack_frame.pattern, "g") }];
    } catch {
      return [];
    }
  });
}

/** Os trechos de stack trace de uma linha do terminal, em ordem e sem sobreposição. */
export function findFrames(text: string, patterns: FramePattern[]): StackFrame[] {
  const frames: StackFrame[] = [];
  for (const { profile, regex } of patterns) {
    regex.lastIndex = 0;
    for (const match of text.matchAll(regex)) {
      const file = match.groups?.file;
      const symbol = match.groups?.symbol || file;
      if (!symbol || !file || match[0].length === 0) continue;
      const start = match.index;
      const end = start + match[0].length;
      if (frames.some((f) => start < f.end && f.start < end)) continue;
      const line = match.groups?.line ? Number(match.groups.line) : null;
      frames.push({ profile, symbol, file, line: Number.isFinite(line) && line! > 0 ? line : null, start, end });
    }
  }
  return frames.sort((a, b) => a.start - b.start);
}
