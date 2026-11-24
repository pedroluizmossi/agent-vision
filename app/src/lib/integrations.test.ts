import { expect, test } from "vitest";
import { parseBoardUrl } from "@/lib/integrations";

test("lê organização, projeto, time e nível da URL do board", () => {
  expect(
    parseBoardUrl("https://dev.azure.com/senior-sistemas/Pesquisa%20e%20Arquitetura/_boards/board/t/PTFCTZ/Stories"),
  ).toEqual({
    organization: "https://dev.azure.com/senior-sistemas",
    project: "Pesquisa e Arquitetura",
    team: "PTFCTZ",
    backlog: "requirements",
  });
  expect(parseBoardUrl("https://dev.azure.com/acme/Proj/_backlogs/backlog/Time%20A/Features?showParents=true")).toEqual({
    organization: "https://dev.azure.com/acme",
    project: "Proj",
    team: "Time A",
    backlog: "features",
  });
  expect(parseBoardUrl("https://acme.visualstudio.com/DefaultCollection/Proj/_sprints/taskboard/Time/Proj/Sprint%201")).toMatchObject({
    organization: "https://acme.visualstudio.com",
    project: "Proj",
    team: "Time",
  });
  expect(parseBoardUrl("https://dev.azure.com/acme/Proj")).toEqual({
    organization: "https://dev.azure.com/acme",
    project: "Proj",
    team: "",
  });
  expect(parseBoardUrl("https://github.com/dono/app")).toBeNull();
  expect(parseBoardUrl("não é url")).toBeNull();
});
