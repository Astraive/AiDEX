import { PageHeader } from "@aidex/ui/components";
import { PageFrame } from "@aidex/ui/desktop";
import { useNavigation } from "../../app/providers/navigation";
import { tabOf } from "../../lib/routes";
import { LiveApprovalsPanel } from "../approvals/LiveApprovalsPanel";
import { OverviewPanel } from "./OverviewPanel";
import { SandboxPanel } from "./SandboxPanel";
import { VaultPanel } from "./VaultPanel";
import { securityTabs, type SecurityTab } from "./tabs";
import { useSecurityStatus } from "./useSecurityStatus";

/**
 * One section of the security settings: overview, vault, sandbox and policy, or approvals. The page
 * owns the shared status (`useSecurityStatus`, one poll every 5 s) and passes it down.
 */
export function SecurityPage() {
  const { route, replace } = useNavigation();
  const tab = tabOf(route, "security");
  const status = useSecurityStatus(tab === "overview" || tab === "sandbox");
  const openTab = (next: SecurityTab) => replace({ page: "security", tab: next });
  const section = securityTabs.find(({ value }) => value === tab);

  return (
    <PageFrame width="default">
      <PageHeader title={section?.title} description={section?.description} />
      {tab === "overview" ? <OverviewPanel status={status} onOpenTab={openTab} /> : null}
      {tab === "vault" ? <VaultPanel status={status} /> : null}
      {tab === "sandbox" ? <SandboxPanel execution={status.execution.data} /> : null}
      {tab === "approvals" ? <LiveApprovalsPanel version={status.version} onChanged={status.refresh} /> : null}
    </PageFrame>
  );
}
