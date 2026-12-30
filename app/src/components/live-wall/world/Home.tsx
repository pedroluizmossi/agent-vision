// O terreno do usuário: a casa, o farol e, com serviços rodando, o moinho.
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { NodeProps } from "@xyflow/react";
import type { Spot } from "@/lib/skins";
import type { HomeNode, HomeSignsNode } from "./nodes";
import { PieceArt, PieceAt } from "./PieceArt";

const Tag = ({ children, at: [x, y] }: { children: ReactNode; at: Spot }) => (
  <span className="av-world-sign bg-bg border-line absolute max-w-44 origin-top -translate-x-1/2 truncate rounded-pill border px-2.5 py-0.5 text-xs" style={{ left: x, top: y + 6 }}>{children}</span>
);

export function Home({ data: { skin, services } }: NodeProps<HomeNode>) {
  const { home, pieces } = skin;
  const { house, tower, mill } = home.places;
  return (
    <div className="relative" style={{ width: home.width, height: home.height }}>
      <PieceArt art={home} />
      <PieceAt art={pieces.house} at={house} />
      {services.length > 0 && <PieceAt art={pieces.mill} at={mill} />}
      <PieceAt art={pieces.tower} at={tower} />
    </div>
  );
}

export function HomeSigns({ data: { skin: { home }, services } }: NodeProps<HomeSignsNode>) {
  const { t } = useTranslation();
  const { house, mill } = home.places;
  return (
    <div className="pointer-events-none relative" style={{ width: home.width, height: home.height }}>
      <Tag at={house}><span className="font-medium">{t("live.world.you")}</span></Tag>
      {services.length > 0 && (
        <Tag at={mill}>{services.length === 1 ? [services[0]!.name, services[0]!.port].filter(Boolean).join(" · ") : t("live.world.services", { count: services.length })}</Tag>
      )}
    </div>
  );
}
