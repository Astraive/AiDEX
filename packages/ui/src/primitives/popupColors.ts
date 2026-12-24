import { createContext } from "react";
import type { builtInColors } from "../themes/builtInColors";

/**
 * The colors for what opens from the surface around: a list, menu, popover or tooltip is placed outside that
 * surface in the page, so a `Dialog` with `builtInColors` hands its colors on through here.
 */
export const PopupColors = createContext<typeof builtInColors | undefined>(undefined);
