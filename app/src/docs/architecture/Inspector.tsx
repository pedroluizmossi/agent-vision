import { useContext } from "react";
import { useTranslation } from "react-i18next";
import { ArrowRight, ArrowUpRight, BookOpen, CodeXml } from "lucide-react";
import { DocNavigate } from "../blocks";
import { openExternal } from "@/lib/links";
import { vertices, views, type Language, type Link } from "./model";
import { PlainButton } from "@/components/PlainButton";

export function CodeReference({ source }: { source: string }) {
  const { t } = useTranslation();
  return (
    <PlainButton className="arch-code" title={t("arch.path")} onClick={() => void openExternal(
      "https://github.com/pedroluizmossi/agent-vision/blob/master/" + source,
    )}>
      <CodeXml aria-hidden size={14} />{source}<ArrowUpRight aria-hidden size={13} />
    </PlainButton>
  );
}

function Payload({ example }: { example: Pick<Link, "request" | "response"> }) {
  const { t } = useTranslation();
  if (!example.request && !example.response) return null;
  return (
    <details className="arch-payload">
      <summary>{t("arch.example")}</summary>
      {(["request", "response"] as const).map((key) => example[key] && (
        <div key={key}>
          <strong>{t(`arch.${key}`)}</strong>
          <pre>{JSON.stringify(example[key], null, 2)}</pre>
        </div>
      ))}
    </details>
  );
}

export function Inspector({ id, lang, edges, pick, enter, view }: {
  id: string; lang: Language; edges: Link[]; pick: (id: string) => void; enter: (view: string) => void; view: string;
}) {
  const { t } = useTranslation();
  const follow = useContext(DocNavigate);
  const vertex = vertices[id];
  const link = edges.find((e) => e.id === id);
  const item = vertex ?? link;
  if (!item) return <p className="arch-note">{t("arch.pick")}</p>;
  const source = item.source ?? (link && vertices[link.from].source);
  return (
    <div className="arch-info">
      <div>
        <h4>{link ? `${vertices[link.from].label} → ${vertices[link.to].label} · ${link.label}` : item.label}</h4>
        <p>{item[lang]}</p>
        {source && <CodeReference source={source} />}
        {link && <Payload example={link} />}
      </div>
      <div className="arch-related">
        {vertex && (["from", "to"] as const).map((side) => {
          const matches = edges.filter((edge) => edge[side === "from" ? "to" : "from"] === id);
          return matches.length > 0 && <div key={side}>
            <span>{t(`arch.${side}`)}</span>
            {matches.map((edge) => <PlainButton key={edge.id} onClick={() => pick(edge.id)}>{vertices[edge[side]].label}</PlainButton>)}
          </div>;
        })}
        {link && <div>{[link.from, link.to].map((node) => <PlainButton key={node} onClick={() => pick(node)}>{vertices[node].label}</PlainButton>)}</div>}
        {vertex?.view && vertex.view !== view && <PlainButton className="arch-link" onClick={() => enter(vertex.view!)}>
          {t("arch.open")} · {views[vertex.view][lang]} <ArrowRight aria-hidden size={14} />
        </PlainButton>}
        {item.doc && <PlainButton className="arch-link" onClick={() => follow(item.doc!)}>
          <BookOpen aria-hidden size={14} />{t("arch.related")}
        </PlainButton>}
      </div>
    </div>
  );
}
