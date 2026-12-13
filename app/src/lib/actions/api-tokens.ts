import { Trash2Icon } from "lucide-react";
import type { ApiToken } from "@/api";
import { resourceAction, targetReader } from "./resource";

/**
 * As operações de um token com escopo, declaradas uma vez. O alvo é só dado; quem executa é o
 * `ApiTokenActionHost`, dono da confirmação de revogar. Criar é o formulário do painel (o valor aparece uma vez,
 * só no diálogo).
 */
export type ApiTokenTarget = { kind: "api-token"; token: ApiToken };

export const apiTokenOf = targetReader<ApiTokenTarget>("api-token", "token");

export const API_TOKEN_ACTIONS = [
  resourceAction("api-token", apiTokenOf)("apiToken.revoke", "apiTokens.revoke", Trash2Icon, [1, 0], { destructive: true }),
];
