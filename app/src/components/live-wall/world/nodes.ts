// Os nós do palco: o terreno de cada um e, à parte, as placas, que ficam por cima da luz do farol e de qualquer terreno.
import type { Node } from "@xyflow/react";
import type { Service } from "@/api";
import type { LiveHelper } from "@/lib/live-board";
import type { Phase } from "@/lib/live-presence";
import type { WorldActor, WorldPlot } from "@/lib/live-world";
import type { Skin, Terrain } from "@/lib/skins";

export type HomeNode = Node<{ skin: Skin; services: Service[] }, "home">;
export type HomeSignsNode = Node<{ skin: Skin; services: Service[] }, "homeSigns">;
export type SignNode = Node<{ plot: WorldPlot; phase: Phase; project: string | null; hidden: number; onOpen: (opened: WorldActor["open"]) => void }, "sign">;
export type PlotNode = Node<{
  skin: Skin;
  terrain: Terrain;
  plot: WorldPlot;
  phase: Phase;
  opened: string | null;
  onOpen: (opened: WorldActor["open"]) => void;
  onHelper: (helper: LiveHelper) => void;
}, "plot">;
