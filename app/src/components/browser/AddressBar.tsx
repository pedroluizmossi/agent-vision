import { useDeferredValue, useState } from "react";
import { useTranslation } from "react-i18next";
import { GlobeIcon, SearchIcon, ServerIcon } from "lucide-react";
import { Autocomplete, AutocompleteContent, AutocompleteInput, AutocompleteItem, AutocompleteItemIcon, AutocompleteList } from "@ui-sdk/react/autocomplete";
import { isAddress, resolveAddress, SEARCH_LABEL, searchUrl, shortUrl } from "@/lib/browser-address";
import { useBrowserHistory } from "@/lib/browser-plugin";
import { hasProcess, portUrl, useServices } from "@/lib/services";
import { useUserSettings } from "@/lib/settings-context";

/**
 * A barra de endereço: um endereço abre como está, e o resto vira busca. As sugestões só aparecem com o usuário digitando, porque a
 * página da janela sai da frente enquanto a lista está por cima dela.
 */
export function AddressBar({ pluginId, address, onGo }: { pluginId: string; address: string; onGo: (url: string) => void }) {
  const { t } = useTranslation();
  const { browserSearch } = useUserSettings();
  const [draft, setDraft] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  const typed = useDeferredValue(draft?.trim() ?? "");
  const typing = draft !== null && typed !== "";
  const pages = useBrowserHistory(pluginId, typed, 6, typing).data ?? [];
  const services = useServices(typing).data ?? [];
  const needle = typed.toLowerCase();
  const running = services.filter((s) => s.port != null && hasProcess(s.status) && (s.name.toLowerCase().includes(needle) || portUrl(s.port).includes(needle)));

  const go = (text: string) => {
    if (!text.trim()) return;
    setDraft(null);
    setOpen(false);
    onGo(resolveAddress(text, browserSearch));
  };
  const search = searchUrl(typed, browserSearch);
  const known = new Set(running.map((s) => portUrl(s.port!)));

  return (
    <form className="min-w-0 flex-1" onSubmit={(e) => {
      e.preventDefault();
      go(draft ?? address);
    }}>
      <Autocomplete
        value={draft ?? address}
        onValueChange={(value, { reason }) => {
          setDraft(value);
          setOpen(reason === "input-change" && value.trim() !== "");
        }}
        open={open && typing}
        onOpenChange={setOpen}
        filter={false}
        modal={false}
        submitOnSelect
        onSubmit={(value, { event }) => {
          event?.preventDefault();
          go(value);
        }}
      >
        <AutocompleteInput
          aria-label={t("nativeBrowser.address")}
          placeholder={t("nativeBrowser.addressHint", { search: SEARCH_LABEL[browserSearch] })}
          className="w-full focus-visible:outline-1 focus-visible:-outline-offset-1"
          spellCheck={false}
          onFocus={(e) => e.target.select()}
          onBlur={() => {
            setDraft(null);
            setOpen(false);
          }}
        />
        <AutocompleteContent className="max-w-[min(44rem,90vw)]">
          <AutocompleteList className="max-h-72 overflow-y-auto">
            {running.map((s) => (
              <Suggestion key={s.id} icon={ServerIcon} url={portUrl(s.port!)} title={s.name} />
            ))}
            {pages.filter((page) => !known.has(page.url.replace(/\/$/, ""))).map((page) => (
              <Suggestion key={page.url} icon={GlobeIcon} url={page.url} title={page.title} />
            ))}
            {!/^https?:\/\//i.test(typed) && (
              <AutocompleteItem value={search} label={search} aria-label={t("nativeBrowser.searchFor", { text: typed, search: SEARCH_LABEL[browserSearch] })}>
                <AutocompleteItemIcon><SearchIcon aria-hidden className="size-3.5" /></AutocompleteItemIcon>
                <span className="truncate">{t(isAddress(typed) ? "nativeBrowser.searchInstead" : "nativeBrowser.searchFor", { text: typed, search: SEARCH_LABEL[browserSearch] })}</span>
              </AutocompleteItem>
            )}
          </AutocompleteList>
        </AutocompleteContent>
      </Autocomplete>
    </form>
  );
}

function Suggestion({ icon: Icon, url, title }: { icon: typeof GlobeIcon; url: string; title: string }) {
  return (
    <AutocompleteItem value={url} label={url} aria-label={[title, shortUrl(url)].filter(Boolean).join(", ")}>
      <AutocompleteItemIcon><Icon aria-hidden className="size-3.5" /></AutocompleteItemIcon>
      <span className="flex min-w-0 items-baseline gap-2">
        <span className="truncate">{title || shortUrl(url)}</span>
        {title && <span className="text-muted-fg truncate text-xs">{shortUrl(url)}</span>}
      </span>
    </AutocompleteItem>
  );
}
