// O que passa entre os mascotes de uma equipe: quem pediu a quem e a última mensagem.
import type { CSSProperties } from "react";
import { useNow } from "@/hooks/use-now";
import type { WorldActor, WorldMail } from "@/lib/live-world";
import type { Skin, Spot } from "@/lib/skins";
import { PieceArt, PieceAt } from "./PieceArt";

/** Um arco entre dois pontos. */
const curve = ([ax, ay]: Spot, [bx, by]: Spot, lift: number) => `M${ax} ${ay}Q${(ax + bx) / 2} ${Math.min(ay, by) - lift} ${bx} ${by}`;
/** A altura do peito, de onde saem os arcos, para não riscar os rostos. */
const CHEST = 32;

export interface Order {
  key: string;
  from: Spot;
  to: Spot;
}

/** Quem está ligado ao apontado: quem delegou a ele e quem ele delegou. */
export function ordersOf(pointed: string | null, seen: readonly { actor: WorldActor; at: Spot }[]): { links: Order[]; linked: ReadonlySet<string> } {
  const spots = new Map(seen.map(({ actor, at }) => [actor.key, at]));
  const linked = new Set<string>();
  const links = pointed == null ? [] : seen.flatMap(({ actor: { key, parent }, at }): Order[] => {
    const from = parent && spots.get(parent);
    if (!from || (key !== pointed && parent !== pointed)) return [];
    linked.add(key).add(parent);
    return [{ key, from, to: at }];
  });
  return { links, linked };
}

/** De quem para quem foi o pedido, a partir do mascote apontado: até quem delegou a ele e até quem ele delegou. Por cima de todos. */
export function Orders({ skin, links }: { skin: Skin; links: Order[] }) {
  const color = `light-dark(${skin.trail[0]}, ${skin.trail[1]})`;
  return (
    <svg aria-hidden className="pointer-events-none absolute inset-0 overflow-visible" width="1" height="1">
      {links.map(({ key, from, to }) => {
        const path = curve([from[0], from[1] - CHEST], [to[0], to[1] - CHEST], 46);
        return (
          <g key={key} data-order={key}>
            <path className="av-world-order av-world-order-edge" d={path} />
            <path className="av-world-order" style={{ stroke: color }} d={path} />
            <circle className="av-world-order-end" cx={to[0]} cy={to[1] - CHEST} r="6" style={{ fill: color }} />
          </g>
        );
      })}
    </svg>
  );
}

/** Por quanto tempo uma mensagem deixa o envelope à vista, e por quanto ele voa entre os dois. */
const MAIL_MS = 2 * 60_000;
const FLIGHT_MS = 20_000;

/** A última mensagem: voa de quem mandou até quem recebe, se os dois estão à vista, e depois fica ao lado da ilha por um tempo. */
export function Mail({ skin, mail, spots, at }: { skin: Skin; mail: WorldMail; spots: ReadonlyMap<string, Spot>; at: Spot }) {
  const age = useNow(5_000) - mail.at;
  if (age >= MAIL_MS) return null;
  const art = skin.pieces.mail;
  const from = mail.from && spots.get(mail.from);
  const to = mail.to && spots.get(mail.to);
  if (!from || !to || from === to || age >= FLIGHT_MS) return <PieceAt art={art} at={at} />;
  const path = curve([from[0], from[1] - 40], [to[0], to[1] - 40], 70);
  return <span key={mail.id} data-flight className="av-world-flight pointer-events-none absolute top-0 left-0" style={{ offsetPath: `path("${path}")` } as CSSProperties}><PieceArt art={art} /></span>;
}
