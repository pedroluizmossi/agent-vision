import { fireEvent, screen } from "@testing-library/react";

/** Abre o menu "Mais" da tarefa e escolhe um item; com `sub`, escolhe dentro do submenu `item`. */
export async function chooseMore(item: string, sub?: string) {
  fireEvent.click(await screen.findByRole("button", { name: "Mais" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: item }));
  if (sub) fireEvent.click(await screen.findByRole("menuitem", { name: sub }));
}
