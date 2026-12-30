import { useTranslation } from "react-i18next";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { skinChoices } from "@/lib/skins";

/** Lado a lado, até este tanto de visuais; com mais, uma lista. */
const SIDE_BY_SIDE = 3;

/** Troca o visual sem sair do Mundo: os do app e os instalados pela loja. */
export function SkinPicker({ value, onChange }: { value: string; onChange: (id: string) => void }) {
  const { t, i18n } = useTranslation();
  const choices = skinChoices(i18n.language);
  // Em prévia, o visual ainda não é uma escolha: quem decide é a faixa da loja.
  if (choices.length < 2 || !choices.some(([id]) => id === value)) return null;
  if (choices.length <= SIDE_BY_SIDE) {
    return (
      <SegmentedControl aria-label={t("settings.liveSkin")} value={value} onValueChange={(id) => id && onChange(id)} className="text-xs">
        <SegmentedControlIndicator />
        {choices.map(([id, name]) => <SegmentedControlItem key={id} value={id}>{name}</SegmentedControlItem>)}
      </SegmentedControl>
    );
  }
  return (
    <Select value={value} onValueChange={(id) => typeof id === "string" && onChange(id)} items={choices.map(([value, label]) => ({ value, label }))}>
      <SelectTrigger aria-label={t("settings.liveSkin")} title={t("settings.liveSkin")} className="min-w-28 justify-between text-xs"><SelectValue /></SelectTrigger>
      <SelectContent>{choices.map(([id, name]) => <SelectItem key={id} value={id}>{name}</SelectItem>)}</SelectContent>
    </Select>
  );
}
