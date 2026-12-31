import { useEffect, useRef, useState } from "react";
import { Brand, CodeBlock, MediaItem, Notice } from "@aidex/ui/components";
import { FocusLayout } from "@aidex/ui/desktop";
import { ArrowRightIcon, HardDriveIcon, KeyIcon, LockIcon, LockOpenIcon } from "@aidex/ui/icons";
import { Button, Card, Checkbox, Container, Heading, IconBadge, Stack, StatusIndicator, Text } from "@aidex/ui/primitives";
import { builtInColors } from "@aidex/ui/themes";
import { removableLabels } from "@aidex/client/dto/drive";
import { ErrorKind, toAidexError } from "@aidex/client/errors";
import { formatBytes } from "@aidex/client/format";
import { call } from "@aidex/client/rpc";
import { useAidexStatus } from "../../hooks/useAidexStatus";
import { useDriveReport } from "../../hooks/useCoreReports";
import { useRpc } from "../../hooks/useRpc";
import { CoreStatusNotice } from "../system/CoreStatusNotice";
import { driveSourceLabels } from "../system/labels";
import { stepLabel } from "../onboarding/steps";
import { confirmRecovery, isUnconfirmed, markUnconfirmed } from "./recovery";
import { UnlockForm, type UnlockMethod } from "./UnlockForm";
import { VaultSetupForm } from "./VaultSetupForm";

type Props = { onContinue: () => void };

/**
 * Drive and vault before the workspace: the live drive, AiDEX Core status, and the drive's vault
 * through `vault.status`, `vault.init`, and `vault.unlock`. Secrets go straight to the daemon over
 * the authenticated local IPC and are never kept in this page's state after submit.
 */
export function UnlockPage({ onContinue }: Props) {
  const { status, daemonRunning } = useAidexStatus();
  const drive = useDriveReport();
  const vault = useRpc("vault.status");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const [recoveryKey, setRecoveryKey] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  // Set once the user went past the note that the key was never confirmed.
  const [acknowledged, setAcknowledged] = useState(false);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const continued = useRef(false);

  const resolved = status?.drive.state === "resolved" ? status.drive : null;
  const volume = drive.data?.volume ?? null;
  const driveTitle = volume?.label ?? resolved?.root ?? "No drive selected";
  const driveDetail = resolved
    ? [resolved.root, volume ? removableLabels[volume.removable] : null, volume ? formatBytes(volume.total_bytes) : null, driveSourceLabels[resolved.source]]
        .filter(Boolean)
        .join(" · ")
    : "Choose a drive to see your data.";

  const run = async (job: () => Promise<unknown>, failure: (message: string, kind: string) => string) => {
    setBusy(true);
    setError(undefined);
    try {
      await job();
      vault.refetch();
    } catch (caught) {
      const aidexError = toAidexError(caught);
      setError(failure(aidexError.message, aidexError.kind));
    } finally {
      setBusy(false);
    }
  };

  const unlock = ({ method, secret }: { method: UnlockMethod; secret: string }) =>
    void run(
      () => call("vault.unlock", method === "password" ? { passphrase: secret } : { recovery_key: secret }),
      (message, kind) =>
        kind === ErrorKind.vaultLocked
          ? `That ${method === "password" ? "passphrase" : "recovery key"} did not unlock the vault.`
          : message,
    );

  const create = ({ passphrase, recovery }: { passphrase: string; recovery: boolean }) =>
    void run(async () => {
      const created = await call("vault.init", { passphrase, recovery });
      if (created.recovery_key) {
        markUnconfirmed(sessionStorage, created.vault_id);
        setRecoveryKey(created.recovery_key);
      }
    }, (message) => message);

  const state = vault.data?.state;
  const notSupported = vault.error?.kind === ErrorKind.methodNotFound;
  // A reload lost the key before the user said it was saved.
  const lost = !recoveryKey && !acknowledged && state === "unlocked" && isUnconfirmed(sessionStorage, vault.data?.vault_id);
  // Nothing left to ask: go on by itself.
  const passed = state === "unlocked" && daemonRunning && !recoveryKey && !lost;

  const proceed = () => {
    if (continued.current) return;
    continued.current = true;
    onContinue();
  };
  useEffect(() => {
    if (passed) proceed();
  }, [passed]);

  const view = recoveryKey
    ? { step: "passphrase" as const, title: "Save your recovery key", lead: "You see it only once." }
    : lost
      ? { step: "passphrase" as const, title: "Your recovery key was not saved", lead: "It cannot be shown again." }
      : state === "missing"
        ? { step: "passphrase" as const, title: "Create your passphrase", lead: "It encrypts the keys and threads AiDEX keeps on this drive. Your project files are not encrypted." }
        : state === "locked"
          ? { step: null, title: "Unlock your drive", lead: "Your encrypted AI workspace" }
          : state === "unavailable"
            ? { step: null, title: "Your drive's vault cannot be used", lead: "AiDEX cannot open it." }
            : state === "unlocked" || (!vault.error && daemonRunning)
            ? { step: null, title: "Opening your drive", lead: "Checking the vault." }
            : { step: null, title: "Your drive is not ready", lead: "AiDEX cannot read its vault yet." };

  useEffect(() => headingRef.current?.focus(), [view.title]);

  const vaultBody = () => {
    if (recoveryKey) {
      return (
        <Stack gap={5}>
          <MediaItem
            media={<IconBadge tone="accent" icon={<KeyIcon />} />}
            title="Your recovery key"
            titleLevel={2}
            description="It unlocks the drive if you forget the passphrase. AiDEX keeps no copy."
          />
          <CodeBlock title="Recovery key" code={recoveryKey} />
          <Checkbox
            label="I saved this key somewhere safe"
            checked={saved}
            onChange={(event) => setSaved(event.target.checked)}
          />
          <Button
            variant="tonal"
            size="lg"
            align="center"
            fullWidth
            disabled={!saved}
            trailing={<ArrowRightIcon />}
            onClick={() => {
              confirmRecovery(sessionStorage);
              setRecoveryKey(null);
              proceed();
            }}
          >
            Continue
          </Button>
        </Stack>
      );
    }
    if (lost) {
      return (
        <Stack gap={5}>
          <Notice tone="warning">
            The window was reloaded before you said you saved the key. Your passphrase still unlocks the drive. If you
            forget it and did not save the key, what is encrypted on the drive cannot be recovered.
          </Notice>
          <Button
            variant="tonal"
            size="lg"
            align="center"
            fullWidth
            trailing={<ArrowRightIcon />}
            onClick={() => {
              confirmRecovery(sessionStorage);
              setAcknowledged(true);
            }}
          >
            I understand, continue
          </Button>
        </Stack>
      );
    }
    if (!daemonRunning) {
      return (
        <MediaItem
          media={<IconBadge icon={<LockIcon />} />}
          title="Vault status unavailable"
          titleLevel={2}
          description="AiDEX Core is not running, so the vault on this drive cannot be checked or unlocked."
          trailing={<StatusIndicator tone="neutral" label="Unknown" />}
        />
      );
    }
    if (notSupported) {
      return (
        <MediaItem
          media={<IconBadge icon={<LockIcon />} />}
          title="Vault not available"
          titleLevel={2}
          description="This AiDEX Core has no vault service, so there is nothing to unlock and no password is asked for."
          trailing={<StatusIndicator tone="warning" label="Not set up" />}
        />
      );
    }
    if (vault.error) return <Notice tone="warning">Cannot read the vault status: {vault.error.message}</Notice>;
    if (!vault.data) return <Text tone="secondary">Checking the vault…</Text>;
    switch (state) {
      case "missing":
        return <VaultSetupForm onSubmit={create} busy={busy} error={error} />;
      case "locked":
        return <UnlockForm onSubmit={unlock} busy={busy} error={error} />;
      case "unlocked":
        return (
          <MediaItem
            media={<IconBadge tone="accent" icon={<LockOpenIcon />} />}
            title="Vault unlocked"
            titleLevel={2}
            description={`${vault.data.secrets ?? 0} secrets on this drive. Agents receive handles, never values.`}
            trailing={<StatusIndicator tone="success" label="Unlocked" />}
          />
        );
      default:
        return (
          <Notice tone="danger" role="alert">
            The vault on this drive cannot be used{vault.data.message ? `: ${vault.data.message}` : "."} Nothing was changed.
          </Notice>
        );
    }
  };

  const unlocked = state === "unlocked";

  return (
    <FocusLayout>
      <Container size="xs" verticallyCentered>
        <Stack gap={10}>
          <Stack gap={2} align="center">
            <Brand size="xl" layout="stacked" />
            {view.step ? (
              <Text tone="muted" align="center">
                {stepLabel(view.step)}
              </Text>
            ) : null}
            <Heading ref={headingRef} tabIndex={-1} level={1} size="title" align="center">
              {view.title}
            </Heading>
            <Text variant="lead" tone="secondary" align="center">
              {view.lead}
            </Text>
          </Stack>
          <Stack gap={6}>
            <Card padding="md">
              <MediaItem
                media={<IconBadge icon={<HardDriveIcon />} />}
                title={driveTitle}
                description={driveDetail}
                trailing={<StatusIndicator tone={resolved ? "success" : "warning"} label={resolved ? "Detected" : "No drive"} />}
              />
            </Card>
            {resolved ? <CoreStatusNotice requires="daemon" /> : null}
            <Card {...builtInColors}>
              <Stack gap={6}>
                {vaultBody()}
                {recoveryKey || lost ? null : (
                  <Button
                    variant={unlocked ? "tonal" : "ghost"}
                    size="lg"
                    align="center"
                    fullWidth
                    trailing={<ArrowRightIcon />}
                    onClick={onContinue}
                  >
                    {unlocked || !daemonRunning || notSupported
                      ? "Continue"
                      : state === "missing"
                        ? "Continue without a vault"
                        : "Continue without unlocking"}
                  </Button>
                )}
              </Stack>
            </Card>
          </Stack>
        </Stack>
      </Container>
    </FocusLayout>
  );
}
