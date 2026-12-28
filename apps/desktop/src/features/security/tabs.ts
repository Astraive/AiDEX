import type { ComponentType } from "react";
import { ClipboardCheckIcon, KeyIcon, LockIcon, ShieldIcon, type IconProps } from "@aidex/ui/icons";
import type { PageTab } from "../../lib/routes";

export type SecurityTab = PageTab<"security">;

type Section = {
  value: SecurityTab;
  /** In the settings navigation, under the heading "Security". */
  label: string;
  /** Of the page. */
  title: string;
  description?: string;
  Icon: ComponentType<IconProps>;
};

/** Sections of the security settings, in the order of the settings navigation. */
export const securityTabs: readonly Section[] = [
  {
    value: "overview",
    label: "Overview",
    title: "Security overview",
    description: "What agents may do right now, and what waits for you.",
    Icon: ShieldIcon,
  },
  { value: "vault", label: "Vault and secrets", title: "Vault and secrets", Icon: KeyIcon },
  { value: "sandbox", label: "Sandbox and policies", title: "Sandbox and policies", Icon: LockIcon },
  { value: "approvals", label: "Approvals", title: "Approvals", Icon: ClipboardCheckIcon },
];
