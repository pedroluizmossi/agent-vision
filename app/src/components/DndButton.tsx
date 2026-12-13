import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { BellIcon, BellOffIcon } from "lucide-react";
import { useNow } from "@/hooks/use-now";
import { DND_EVENT, dndUntil, nextMorning, setDnd } from "@/lib/dnd";
import { timeOfDay } from "@/lib/format";
import { defineControl } from "@/lib/control-actions";

const hourAction = defineControl("dndButton.hour", "dnd.hour");


/** Cala os avisos de fim de tarefa por um tempo, sem mexer nas configurações. */
export function DndButton() {
  const { t } = useTranslation();
  const now = useNow(60_000);
  const [, bump] = useState(0);
  useEffect(() => {
    const update = () => bump((n) => n + 1);
    window.addEventListener(DND_EVENT, update);
    return () => window.removeEventListener(DND_EVENT, update);
  }, []);
  const until = dndUntil(now);
  const label = until ? t("dnd.activeUntil", { time: timeOfDay(new Date(until).toISOString()) }) : t("dnd.label");
  return (
    <Menu {...hourAction.menu((value) => {
      const current = Date.now();
      if (value === "hour") setDnd(current + 3_600_000);
      else if (value === "morning") setDnd(nextMorning(current));
      else setDnd(null);
    })}>
      <MenuTrigger aria-label={label} title={label} className={until ? "text-primary" : undefined}>
        {until ? <BellOffIcon aria-hidden /> : <BellIcon aria-hidden />}
      </MenuTrigger>
      <MenuContent className="min-w-48">
        <MenuItem value="hour">{t("dnd.hour")}</MenuItem>
        <MenuItem value="morning">{t("dnd.morning")}</MenuItem>
        {until && <MenuItem value="off">{t("dnd.off")}</MenuItem>}
      </MenuContent>
    </Menu>
  );
}
