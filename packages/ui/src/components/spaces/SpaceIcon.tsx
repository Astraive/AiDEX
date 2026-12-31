import { createElement } from "react";
import type { IconProps } from "../../icons";
import { spaceColorOf, spaceIconOf, type SpaceLook } from "./spaceLook";

export type SpaceIconProps = SpaceLook & Omit<IconProps, "color">;

/** The icon of a space in its color, for a row, a crumb or a menu. The name beside it says which space it is. */
export function SpaceIcon({ icon, color, style, ...props }: SpaceIconProps) {
  // The color is data, not theme, so it is set inline.
  return createElement(spaceIconOf(icon), { ...props, style: { ...style, color: spaceColorOf(color) } });
}
