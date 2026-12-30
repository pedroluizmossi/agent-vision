import { openExternal } from "@/lib/links";
import { PlainButton } from "@/components/PlainButton";

/** De quem são os benchmarks: o nome do serviço, com link quando o plugin diz a página. */
export function BenchmarkCredit({ credit }: { credit: { label: string; site: string | null } | null }) {
  if (!credit) return null;
  const { label, site } = credit;
  return site
    ? <PlainButton onClick={() => void openExternal(site)} className="text-fg hover:underline">{label}</PlainButton>
    : <span className="text-fg">{label}</span>;
}
