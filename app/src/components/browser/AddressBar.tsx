import { useDeferredValue, useState } from "react";
import { useTranslation } from "react-i18next";
import { GlobeIcon, SearchIcon, ServerIcon } from "lucide-react";
import { Autocomplete, AutocompleteContent, AutocompleteInput, AutocompleteItem, AutocompleteItemIcon, AutocompleteList } from "@ui-sdk/react/autocomplete";
import { addressParts, isAddress, resolveAddress, SEARCH_LABEL, searchUrl, shortUrl } from "@/lib/browser-address";
import { useBrowserHistory } from "@/lib/browser-plugin";
import { hasProcess, portUrl, useServices } from "@/lib/services";
import { cx } from "@/lib/cx";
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
  const [focused, setFocused] = useState(false);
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
  // Pelo estado, e não por `:focus`: com a janela sem foco o CSS diz que o campo não o tem, e o endereço sumiria.
  const parts = draft === null && !focused ? addressParts(address) : null;
  const known = new Set(running.map((s) => portUrl(s.port!)));

  return (
    <form className="relative min-w-0 flex-1" onSubmit={(e) => {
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
          // Quem mostra o foco é a moldura, que também tem o aviso do agent.
          className={cx("h-7 w-full border-0 bg-transparent px-2.5 text-sm shadow-none outline-none focus-visible:outline-none", parts && "text-transparent")}
          spellCheck={false}
          onFocus={(e) => {
            setFocused(true);
            e.target.select();
          }}
          onBlur={() => {
            setFocused(false);
            setDraft(null);
            setOpen(false);
          }}
        />
        {parts && (
          <span aria-hidden data-slot="browser-address" className="text-muted-fg pointer-events-none absolute inset-0 truncate px-2.5 text-sm leading-7">
            {parts.before}<span className="text-fg">{parts.host}</span>{parts.after}
          </span>
        )}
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
