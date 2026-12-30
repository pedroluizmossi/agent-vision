import { useTranslation } from "react-i18next";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { LiveWall } from "./LiveWall";
import { LiveBoard } from "./live-wall/LiveBoard";

/** PROTÓTIPO: a tela nova ao lado da atual, para comparar. Sai quando uma das duas ficar. */
export function LiveScreen() {
  const { t } = useTranslation();
  const [version, setVersion] = usePersistentState<"wall" | "board">("av.live.version", "wall");
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="border-line flex items-center justify-end gap-2 border-b px-4 py-1.5 text-xs">
        <SegmentedControl aria-label={t("live.version")} value={version} onValueChange={(v) => v && setVersion(v as "wall" | "board")} className="text-xs">
          <SegmentedControlIndicator />
          <SegmentedControlItem value="wall">{t("live.version.wall")}</SegmentedControlItem>
          <SegmentedControlItem value="board">{t("live.version.board")}</SegmentedControlItem>
        </SegmentedControl>
      </div>
      {version === "board" ? <LiveBoard /> : <LiveWall />}
    </div>
  );
}
