import { createContext, useContext } from "react";
import { normalizeSearch } from "@/lib/settings-registry";

export const SettingQuery = createContext("");

export function Match({ text }: { text: string }) {
  const query = useContext(SettingQuery);
  if (!query) return text;
  const words = normalizeSearch(query).split(/\s+/).filter(Boolean);
  return text.split(/([\p{L}\p{M}\p{N}]+)/u).map((part, index) =>
    words.some((word) => normalizeSearch(part).startsWith(word))
      ? <mark key={index} className="bg-primary/20 text-fg rounded-sm">{part}</mark> : part);
}
