import { EyeOffIcon, FilePenLineIcon, GitPullRequestArrowIcon, RocketIcon, ScanSearchIcon } from "lucide-react";
import type { DocRequest, Gap } from "@/api";
import { canIgnore, canMarkReleased, canPrepare, canPublish } from "@/lib/docbot";
import { resourceAction, targetReader } from "./resource";

/**
 * As operações do bot de documentação sobre um pedido (PR) e sobre uma lacuna do parecer, declaradas uma vez. O
 * alvo é só dado: o pedido leva se há análise rodando (`running`), e a lacuna, o nome do projeto de destino que a
 * confirmação de publicar mostra. Quem executa é o `DocbotActionHost`, dono das confirmações de publicar e do
 * motivo de ignorar. A recusa do daemon continua no parecer e no cartão, lida do cache de mutações. Dar retorno
 * (útil, falso) e reler o PR ficam no cartão e no parecer.
 */
export type DocRequestTarget = { kind: "doc-request"; request: DocRequest; running?: boolean };
export type GapTarget = { kind: "gap"; gap: Gap; targetName: string };

export const docRequestOf = targetReader<DocRequestTarget>("doc-request", "request");
export const gapOf = targetReader<GapTarget>("gap", "gap");
const request = resourceAction("doc-request", docRequestOf, "tasks");
const gap = resourceAction("gap", gapOf, "tasks");

export const DOCBOT_ACTIONS = [
  request("docRequest.reanalyze", "docbot.report.reanalyze", ScanSearchIcon, [0, 0], {
    // Uma análise já rodando para o pedido: reanalisar espera ela acabar.
    enabled: (ctx) => !docRequestOf(ctx)?.running,
  }),
  request("docRequest.markReleased", "docbot.markReleased", RocketIcon, [0, 1], { rule: ({ request }) => canMarkReleased(request) }),
  gap("gap.prepare", "docbot.gap.prepare", FilePenLineIcon, [0, 0], { rule: ({ gap }) => canPrepare(gap.state, gap.link.edit) }),
  // Publicar sempre confirma antes, com os arquivos e a nota; com a política pedindo cuidado, confirma de novo.
  gap("gap.publish", "docbot.gap.publish", GitPullRequestArrowIcon, [0, 1], { rule: ({ gap }) => canPublish(gap.state) }),
  gap("gap.ignore", "docbot.gap.ignore", EyeOffIcon, [1, 0], { rule: ({ gap }) => canIgnore(gap.state) }),
];
