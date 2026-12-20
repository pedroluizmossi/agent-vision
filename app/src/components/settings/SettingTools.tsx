import { createContext, useContext } from "react";
import { matchesWords, normalizeSearch, searchWords } from "@/lib/settings-registry";

export const SettingQuery = createContext("");

export function Match({ text }: { text: string }) {
  const query = useContext(SettingQuery);
  if (!query) return text;
  const words = searchWords(query);
  // `_` faz parte da palavra: `AV_MAX_RUNNING` acende inteiro, com a mesma regra da busca.
  return text.split(/([\p{L}\p{M}\p{N}_]+)/u).map((part, index) =>
    words.some((word) => matchesWords([word], normalizeSearch(part)))
      ? <mark key={index} className="bg-primary/20 text-fg rounded-sm">{part}</mark> : part);
}
