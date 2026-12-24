import { Kbd as BaseKbd } from "#components/ui/kbd";
import type { ComponentPropsWithRef } from "react";

export type KbdProps = ComponentPropsWithRef<"kbd">;

/** A key or shortcut. Hidden when keyboard hints are off. */
export function Kbd(props: KbdProps) {
  return <BaseKbd {...props} />;
}
