import { openExternal } from "@/lib/links";

/** De quem são os benchmarks: o nome do serviço, com link quando o plugin diz a página. */
export function BenchmarkCredit({ credit }: { credit: { label: string; site: string | null } | null }) {
  if (!credit) return null;
  const { label, site } = credit;
  return site
    ? <button type="button" onClick={() => void openExternal(site)} className="text-fg hover:underline">{label}</button>
    : <span className="text-fg">{label}</span>;
}
