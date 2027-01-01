import { useEffect, useEffectEvent, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDownIcon, ChevronUpIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import type { Terminal } from "@xterm/xterm";
import type { SearchAddon } from "@xterm/addon-search";
import { colorResolver } from "@/lib/appearance";
import { cx } from "@/lib/cx";

const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";

// A busca no texto de um xterm: a do log dos serviços e a dos terminais.
// O addon de busca só carrega quando a busca abre (fora da carga da abertura).
export function TerminalSearch({
  label,
  term,
  inputRef,
  onClose,
}: {
  label: string;
  term: Terminal | undefined;
  inputRef: RefObject<HTMLInputElement | null>;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [addon, setAddon] = useState<SearchAddon>();
  const [result, setResult] = useState<{ index: number; count: number } | null>(null);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!term) return;
    let disposed = false;
    let loaded: SearchAddon | undefined;
    void import("@xterm/addon-search").then(({ SearchAddon }) => {
      if (disposed) return;
      loaded = new SearchAddon({ highlightLimit: 1000 });
      term.loadAddon(loaded);
      loaded.onDidChangeResults(({ resultIndex, resultCount }) => setResult({ index: resultIndex, count: resultCount }));
      setAddon(loaded);
    });
    return () => {
      disposed = true;
      loaded?.clearDecorations();
      loaded?.dispose();
      setAddon(undefined);
      // Outro terminal (outro serviço ou outra execução): o "3/10" da busca anterior não vale mais.
      setResult(null);
    };
  }, [term]);

  const options = () => {
    const colors = colorResolver(box.current ?? document.body);
    const active = colors.resolve("--ui-primary").hex;
    const match = colors.resolve("--cancelled").hex;
    colors.done();
    return {
      decorations: {
        matchBackground: match,
        matchOverviewRuler: match,
        activeMatchBackground: active,
        activeMatchColorOverviewRuler: active,
      },
    };
  };
  const find = (direction: "next" | "previous", text = query, incremental = false) => {
    if (!addon) return;
    if (!text) {
      addon.clearDecorations();
      setResult(null);
      return;
    }
    if (direction === "next") addon.findNext(text, { ...options(), incremental });
    else addon.findPrevious(text, options());
  };

  // O texto digitado antes de o addon carregar, ou já no campo quando o terminal troca, é buscado agora.
  const resume = useEffectEvent(() => {
    if (query) find("next", query, true);
  });
  useEffect(() => {
    if (addon) resume();
  }, [addon]);

  const status = !query || !result
    ? null
    : result.count === 0
      ? t("services.searchNone")
      : result.index < 0
        ? t("services.searchMany", { count: result.count })
        : t("services.searchCount", { index: result.index + 1, count: result.count });

  return (
    <div ref={box} role="search" className="flex min-w-0 items-center gap-1">
      <Input
        ref={inputRef}
        aria-label={label}
        placeholder={label}
        value={query}
        spellCheck={false}
        onValueChange={(text) => {
          setQuery(text);
          find("next", text, true);
        }}
        onKeyDown={(event) => {
          // O Esc e o Enter que encerram uma composição (IME) são dela, não da busca.
          if (event.nativeEvent.isComposing) return;
          if (event.key === "Escape") {
            // Marcar como tratado impede que o Esc global (devolver o foco à tela) também aja.
            event.preventDefault();
            onClose();
          } else if (event.key === "Enter") {
            event.preventDefault();
            find(event.shiftKey ? "previous" : "next");
          }
        }}
        className="h-7 min-w-0 flex-1 font-mono text-xs"
      />
      <span role="status" className="text-muted-fg shrink-0 text-xs tabular-nums">{status}</span>
      <Button aria-label={t("services.searchPrevious")} title={t("services.searchPrevious")} onClick={() => find("previous")} disabled={!query} className={cx(ghost, "p-0.5")}>
        <ChevronUpIcon aria-hidden className="size-4" />
      </Button>
      <Button aria-label={t("services.searchNext")} title={t("services.searchNext")} onClick={() => find("next")} disabled={!query} className={cx(ghost, "p-0.5")}>
        <ChevronDownIcon aria-hidden className="size-4" />
      </Button>
      <Button aria-label={t("services.searchClose")} title={t("services.searchClose")} onClick={onClose} className={cx(ghost, "p-0.5")}>
        <XIcon aria-hidden className="size-4" />
      </Button>
    </div>
  );
}
