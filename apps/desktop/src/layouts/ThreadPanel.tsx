import type { Ref } from "react";
import { EmptyState } from "@aidex/ui/components";
import { SidePanel } from "@aidex/ui/shell";
import { panelTabs } from "../app/features";
import { useNavigation } from "../app/providers/navigation";

const tabs = panelTabs.map(({ id, label }) => ({ value: id, label }));

/** The selected tab. A tab that no feature registers any more falls back to the first one. */
export const selectedTab = (tab: string | undefined) => panelTabs.find(({ id }) => id === tab) ?? panelTabs[0];

type Props = {
  onClose: () => void;
  /** The chord as a label, e.g. "Ctrl+Alt+B". */
  closeShortcut?: string;
  ref?: Ref<HTMLElement>;
};

/** What belongs to the open thread, beside it: a tab for each feature that registered one. */
export function ThreadPanel({ onClose, closeShortcut, ref }: Props) {
  const { route, panel, setPanel } = useNavigation();
  const { id, label, Panel } = selectedTab(panel.tab);
  return (
    <SidePanel
      ref={ref}
      label="Thread panel"
      tabs={tabs}
      value={id}
      onValueChange={(tab) => setPanel({ tab })}
      expanded={panel.expanded}
      onExpandedChange={(expanded) => setPanel({ expanded })}
      onClose={onClose}
      closeShortcut={closeShortcut}
    >
      {route.id ? (
        <Panel key={route.id} threadId={route.id} />
      ) : (
        <EmptyState title={`${label} of this thread`} description="Send the first message to start the thread." />
      )}
    </SidePanel>
  );
}
