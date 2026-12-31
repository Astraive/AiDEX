import { MenuItem, Tooltip, type MenuItemProps } from "@aidex/ui/primitives";

/** A menu item that is disabled, and says why, while there is a reason. */
export function HeldMenuItem({ heldBecause, ...item }: MenuItemProps & { heldBecause: string | undefined }) {
  const held = heldBecause !== undefined;
  return (
    <Tooltip content={heldBecause} side="right" disabled={!held} describe={held}>
      <MenuItem {...item} disabled={held} />
    </Tooltip>
  );
}
