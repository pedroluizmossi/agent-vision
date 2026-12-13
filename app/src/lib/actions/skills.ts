import { PencilIcon, Trash2Icon } from "lucide-react";
import type { Skill } from "@/api";
import { resourceAction, targetReader } from "./resource";

/**
 * As operações de uma skill da biblioteca, declaradas uma vez. O alvo é só dado; quem executa é o
 * `SkillActionHost`, dono do editor e da confirmação de apagar (que lista os presets e projetos que perdem a
 * skill). Criar e importar das CLIs são formulários do painel de skills.
 */
export type SkillTarget = { kind: "skill"; skill: Skill };

export const skillOf = targetReader<SkillTarget>("skill", "skill");
const skill = resourceAction("skill", skillOf);

export const SKILL_ACTIONS = [
  skill("skill.edit", "skills.menu.edit", PencilIcon, [0, 0]),
  skill("skill.delete", "skills.menu.delete", Trash2Icon, [1, 0], { destructive: true }),
];
