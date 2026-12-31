import { useState } from "react";
import { AlertDialog, InlineCode, KeyValueList, Markdown, Notice, SectionHeader, formatByteSize } from "@aidex/ui/components";
import { PencilIcon, TrashIcon } from "@aidex/ui/icons";
import { Badge, Button, Card, Stack, Text } from "@aidex/ui/primitives";
import { call } from "@aidex/client/rpc";
import type { SkillDetail, SkillSummary } from "@aidex/client/dto/skills";
import { Read } from "../../settings/Read";
import { readable, useAction, useExtensionsQuery, useOpenLink } from "../data";
import { frontMatterText, invocationText, scopeDescriptions, scopeLabels, startsDisabled } from "./skillScopes";

type Props = {
  skill: SkillSummary;
  workspaceId: string | undefined;
  /** Opens the editor for a drive skill with its current text. */
  onEdit: (detail: SkillDetail) => void;
  onDeleted: () => void;
};

/** The selected skill: who can invoke it, where it lives, its front matter, and its rendered instructions. */
export function SkillDetailPane({ skill, workspaceId, onEdit, onDeleted }: Props) {
  const detail = useExtensionsQuery("skill.show", { id: skill.id, ...(workspaceId ? { workspace_id: workspaceId } : {}) });
  const action = useAction();
  const openLink = useOpenLink();
  const [confirmingDelete, setConfirmingDelete] = useState(false);
  const headingId = `skill-detail-${skill.id}`;
  const shown = detail.data?.id === skill.id ? detail.data : undefined;
  const drive = skill.scope === "drive";
  // The shown text has credentials replaced by a marker; saving it would write the marker over them.
  const redacted = shown?.body_redacted === true;

  const remove = async () => {
    const deleted = await action.run("delete", () => call("skill.delete", { name: skill.name }));
    if (!deleted) return;
    setConfirmingDelete(false);
    onDeleted();
  };

  return (
    <section aria-labelledby={headingId}>
      <Stack gap={5}>
        <SectionHeader
          title={<span id={headingId}>{skill.display_name}</span>}
          meta={<Badge tone="neutral" size="sm">{scopeLabels[skill.scope]}</Badge>}
          actions={
            drive ? (
              <Stack direction="row" gap={2}>
                <Button
                  variant="outline"
                  icon={<PencilIcon />}
                  disabled={!shown || shown.body === undefined || redacted}
                  onClick={() => shown && !redacted && onEdit(shown)}
                >
                  Edit
                </Button>
                <Button variant="ghost" icon={<TrashIcon />} onClick={() => setConfirmingDelete(true)}>
                  Delete
                </Button>
              </Stack>
            ) : null
          }
        />
        <Text tone="secondary">{skill.description || "No description."}</Text>
        {skill.error ? (
          <Notice tone="danger" variant="banner">
            This skill can't be used: {skill.error}
          </Notice>
        ) : startsDisabled(skill.scope) && !skill.enabled ? (
          <Notice tone="info">
            Skills from a project stay off until you turn them on. Read the instructions below before you enable this one.
          </Notice>
        ) : null}
        {drive && redacted ? (
          <Notice tone="info">
            This skill contains text that looks like a credential, so AiDEX hides it here and can't edit the skill.
            Edit <InlineCode>{skill.location}</InlineCode> on the drive instead.
          </Notice>
        ) : null}
        <KeyValueList
          items={[
            { label: "Invoked by", value: invocationText(skill) },
            { label: "Source", value: skill.plugin ? `${scopeDescriptions.plugin} (${skill.plugin})` : scopeDescriptions[skill.scope] },
            { label: "Location", value: <InlineCode>{skill.location}</InlineCode> },
            { label: "Size", value: formatByteSize(skill.size_bytes) },
            ...(skill.version ? [{ label: "Version", value: skill.version }] : []),
          ]}
        />
        {shown && shown.front_matter.length > 0 ? (
          <Stack gap={3}>
            <SectionHeader level={3} title="Front matter" meta="SKILL.md" />
            <KeyValueList
              items={shown.front_matter.map((entry) => ({
                label: entry.key,
                value: frontMatterText(entry.value),
              }))}
            />
          </Stack>
        ) : null}
        <Stack gap={3}>
          <SectionHeader level={3} title="Instructions" />
          <Read query={readable(detail)} what="the instructions">
            {({ body }) =>
              body === undefined ? (
                <Text tone="muted">The instructions can't be shown while the skill has an error.</Text>
              ) : (
                <Card padding="md">
                  <Markdown source={body} headingLevelOffset={3} onOpenLink={openLink} />
                </Card>
              )
            }
          </Read>
        </Stack>
      </Stack>
      <AlertDialog
        open={confirmingDelete}
        title={`Delete ${skill.display_name}?`}
        description={`AiDEX removes skills/${skill.name} from the drive. Conversations that used it keep their history.`}
        confirmLabel="Delete skill"
        busy={action.busy !== null}
        error={action.error}
        onConfirm={() => void remove()}
        onClose={() => {
          setConfirmingDelete(false);
          action.clearError();
        }}
      />
    </section>
  );
}

