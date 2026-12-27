import { useEffect, useState } from "react";
import { cx } from "@/lib/cx";
import { useTranslation } from "react-i18next";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { BellIcon, BellOffIcon } from "lucide-react";
import { useNow } from "@/hooks/use-now";
import { DND_EVENT, dndUntil, nextMorning, setDnd } from "@/lib/dnd";
import { shortTime } from "@/lib/format";

/** Cala os avisos de fim de tarefa por um tempo, sem mexer nas configurações. No cabeçalho (`onlyActive`), só aparece ligado: é quando importa saber que os avisos estão calados. */
export function DndButton({ onlyActive = false }: { onlyActive?: boolean }) {
  const { t } = useTranslation();
  const now = useNow(60_000);
  const [, bump] = useState(0);
  useEffect(() => {
    const update = () => bump((n) => n + 1);
    window.addEventListener(DND_EVENT, update);
    return () => window.removeEventListener(DND_EVENT, update);
  }, []);
  const until = dndUntil(now);
  const label = until ? t("dnd.activeUntil", { time: shortTime(new Date(until).toISOString()) }) : t("dnd.label");
  if (onlyActive && !until) return null;
  return (
    <Menu onAction={(value) => {
      const current = Date.now();
      if (value === "hour") setDnd(current + 3_600_000);
      else if (value === "morning") setDnd(nextMorning(current));
      else setDnd(null);
    }}>
      <MenuTrigger aria-label={label} title={label} className={cx("gap-1.5", until != null && "text-primary", onlyActive && "border-transparent bg-transparent px-2 text-xs shadow-none")}>
        {until ? <BellOffIcon aria-hidden /> : <BellIcon aria-hidden />}
        {onlyActive ? <span>{t("dnd.until", { time: shortTime(new Date(until!).toISOString()) })}</span> : <span>{label}</span>}
      </MenuTrigger>
      <MenuContent className="min-w-48">
        <MenuItem value="hour">{t("dnd.hour")}</MenuItem>
        <MenuItem value="morning">{t("dnd.morning")}</MenuItem>
        {until && <MenuItem value="off">{t("dnd.off")}</MenuItem>}
      </MenuContent>
    </Menu>
  );
}
