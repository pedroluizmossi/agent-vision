"use client";

import { createParts } from "@ui-sdk/react/primitive";
import { blocks } from "./blocks";

const { Root: BlocksRoot, List: BlocksList, Item: BlocksItem } = createParts(blocks, {
  root: "div",
  list: "div",
  item: "div",
});

export { BlocksRoot, BlocksList, BlocksItem };
