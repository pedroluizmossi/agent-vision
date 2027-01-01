import { useState } from "react";
import { useTranslation } from "react-i18next";
import { CheckIcon, ChevronDownIcon, GitBranchIcon } from "lucide-react";
import {
  Combobox, ComboboxContent, ComboboxEmpty, ComboboxInput, ComboboxItem, ComboboxItemIndicator, ComboboxList, ComboboxTrigger,
} from "@ui-sdk/react/combobox";
import { cx } from "@/lib/cx";
import { useProjectBranches } from "@/lib/daemon";
import { relative } from "@/lib/format";

/** O valor do item da branch aberta na pasta: partir dela é o padrão, e não precisa ir no pedido. */
const CURRENT = "";

/** De qual branch a worktree parte. `null`: a que a pasta do projeto tem aberta (`current`). */
export function BranchPicker({ projectId, current, value, onChange, line = false }: {
  projectId: string;
  current: string | null;
  value: string | null;
  onChange: (branch: string | null) => void;
  /** Na linha embaixo do campo de mensagem, com cara de texto. */
  line?: boolean;
}) {
  const { t } = useTranslation();
  const [button, setButton] = useState<HTMLButtonElement | null>(null);
  const [query, setQuery] = useState("");
  // Só lê as branches quando a escolha aparece.
  const branches = useProjectBranches(projectId);
  const [now, setNow] = useState(() => Date.now());
  const currentName = current ?? t("workplace.detached");
  const shown = value ?? currentName;
  return (
    <Combobox
      value={value ?? CURRENT}
      onValueChange={(next) => typeof next === "string" && onChange(next === CURRENT ? null : next)}
      itemToLabel={(item) => (item === CURRENT ? currentName : String(item))}
      query={query}
      onQueryChange={setQuery}
      onOpenChange={(open) => {
        if (!open) return;
        setQuery("");
        setNow(Date.now());
        void branches.refetch();
      }}
      onOpenChangeComplete={(open) => { if (!open) button?.focus(); }}
    >
      <ComboboxTrigger
        ref={setButton}
        aria-label={t("workplace.baseNamed", { branch: shown })}
        title={t("workplace.baseHint")}
        className={cx(line
          ? "text-muted-fg hover:text-fg focus-visible:text-fg h-6 w-auto max-w-64 min-w-0 justify-start gap-1 border-transparent bg-transparent px-0 text-xs font-normal shadow-none"
          : "w-full justify-between gap-2")}
      >
        <span className="flex min-w-0 items-center gap-1">
          <GitBranchIcon aria-hidden className="size-3.5 shrink-0" />
          <span className="truncate">{line ? t("workplace.from", { branch: shown }) : shown}</span>
        </span>
        <ChevronDownIcon aria-hidden className={cx("shrink-0", line ? "size-3" : "size-4")} />
      </ComboboxTrigger>
      <ComboboxContent anchor={button} className="w-80 max-w-[calc(100vw-2rem)]">
        <ComboboxInput autoFocus aria-label={t("workplace.search")} placeholder={t("workplace.search")} spellCheck={false} />
        <ComboboxEmpty>{t(branches.isPending ? "workplace.loading" : branches.isError ? "workplace.error" : "workplace.none")}</ComboboxEmpty>
        <ComboboxList className="max-h-64 overflow-y-auto">
          <ComboboxItem value={CURRENT} label={currentName} className="flex items-center justify-between gap-3">
            <span className="min-w-0 truncate">{currentName}</span>
            <span className="text-muted-fg flex shrink-0 items-center gap-1 text-xs">
              {t("workplace.current")}
              <ComboboxItemIndicator><CheckIcon aria-hidden className="size-3.5" /></ComboboxItemIndicator>
            </span>
          </ComboboxItem>
          {(branches.data ?? []).filter((branch) => branch.name !== current).map((branch) => (
            <ComboboxItem key={branch.name} value={branch.name} label={branch.name} className="flex items-center justify-between gap-3">
              <span className="min-w-0 truncate" title={branch.name}>{branch.name}</span>
              <span className="text-muted-fg flex shrink-0 items-center gap-1 text-xs">
                {relative(branch.time, now)}
                <ComboboxItemIndicator><CheckIcon aria-hidden className="size-3.5" /></ComboboxItemIndicator>
              </span>
            </ComboboxItem>
          ))}
        </ComboboxList>
      </ComboboxContent>
    </Combobox>
  );
}
