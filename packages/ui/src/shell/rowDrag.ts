"use client";

import { useState, type DragEvent } from "react";

/** Only this app reads it: a row dropped into a text field or another program leaves nothing there. */
const ROW_TYPE = "application/x-aidex-row";

/** Lets a row be dragged. `onStart` is where the owner says which rows take it, with their `drop`. */
export type RowDrag = { onStart: () => void; onEnd: () => void };

export function dragProps(drag: RowDrag | undefined) {
  if (!drag) return {};
  return {
    draggable: true,
    onDragStart: ({ dataTransfer }: DragEvent) => {
      dataTransfer.effectAllowed = "move";
      // Without data some engines do not start a drag.
      dataTransfer.setData(ROW_TYPE, "");
      // The browser gives up on a drag when the page changes around the row while this event runs.
      setTimeout(drag.onStart);
    },
    onDragEnd: drag.onEnd,
  };
}

/** Takes the dragged row while there is an `onDrop`. Returns whether the row is over it, and its handlers. */
export function useRowDrop(onDrop: (() => void) | undefined) {
  const [over, setOver] = useState(false);
  const accept = (event: DragEvent) => {
    if (!onDrop || !event.dataTransfer.types.includes(ROW_TYPE)) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "move";
    setOver(true);
  };
  return {
    over: over && onDrop !== undefined,
    handlers: {
      onDragEnter: accept,
      onDragOver: accept,
      onDragLeave: ({ currentTarget, relatedTarget }: DragEvent) => {
        if (!(relatedTarget instanceof Node && currentTarget.contains(relatedTarget))) setOver(false);
      },
      onDrop: (event: DragEvent) => {
        setOver(false);
        if (!onDrop || !event.dataTransfer.types.includes(ROW_TYPE)) return;
        event.preventDefault();
        onDrop();
      },
    },
  };
}
