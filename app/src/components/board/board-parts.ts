"use client";

import { createParts } from "@ui-sdk/react/primitive";
import { board } from "./board";

const { Root: BoardRoot, List: BoardList, Card: BoardCard } = createParts(board, {
  root: "div",
  list: "div",
  card: "div",
});

export { BoardRoot, BoardList, BoardCard };
