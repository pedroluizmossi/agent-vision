// Usa somente vozes instaladas. Uma voz remota poderia enviar respostas para outro serviço.
export function spokenExcerpt(text: string) {
  const prose = text.replace(/```[\s\S]*?(```|$)/g, " ").replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/https?:\/\/\S+|[#*_`>]/g, " ").replace(/\s+/g, " ").trim();
  if (prose.length <= 450) return prose;
  const part = prose.slice(0, 450);
  const sentence = part.lastIndexOf(". ");
  const space = part.lastIndexOf(" ");
  return part.slice(0, sentence > 80 ? sentence + 1 : space > 0 ? space : 450) + "…";
}

export function stopSpeech() {
  window.speechSynthesis?.cancel();
}

export function speak(text: string, language: string, ended?: () => void) {
  const synth = window.speechSynthesis;
  const voice = synth?.getVoices().find(v => v.localService && v.lang.toLowerCase().split(/[-_]/)[0] === language.slice(0, 2));
  const excerpt = spokenExcerpt(text);
  if (!voice || !excerpt) return false;
  const utterance = new SpeechSynthesisUtterance(excerpt);
  utterance.voice = voice;
  utterance.lang = voice.lang;
  utterance.onend = utterance.onerror = () => ended?.();
  synth.cancel();
  synth.speak(utterance);
  return true;
}
