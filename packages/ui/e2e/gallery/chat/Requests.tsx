import { Activity, Component, lazy, Suspense, useEffect, useState, type ReactNode } from "react";
import { ApprovalCard, PlanCard, ProgramList, QuestionCard, type ApprovalCardProps, type ApprovalFile, type Question, type QuestionAnswers } from "../../../src/chat";
import { Button, Stack, Text } from "../../../src/primitives";
import { Section } from "./Section";

const PATCH = `diff --git a/src/limit.ts b/src/limit.ts
--- a/src/limit.ts
+++ b/src/limit.ts
@@ -1,4 +1,5 @@
 const LIMIT = 10;
+// Past the limit counts as full too.
 export function isFull(items: number): boolean {
-  return items != LIMIT;
+  return items >= LIMIT;
 }
`;

const LONG_COMMAND = `node -e '\n${Array.from({ length: 40 }, (_, index) => `  console.log("step ${index + 1}");`).join("\n")}\n'\nrm -rf build`;
const PATCH_WITH_MODE = "diff --git a/run.sh b/run.sh\nold mode 100644\nnew mode 100755\n--- a/run.sh\n+++ b/run.sh\n@@ -1,8 +1,8 @@\n-echo no\n+echo yes\n \n \n \n \n \n \n exit 0\n";
const PATCH_TWICE =
  "--- a/src/list.ts\n+++ b/src/list.ts\n@@ -3,2 +3,2 @@ export class List {\n-  size = 10;\n+  size = LIMIT;\n   items = [];\n@@ -40 +40 @@ export class List {\n-  // old\n+  // new\n";
const PATCH_NEW = "--- /dev/null\n+++ b/src/a-file-with-a-name-that-is-a-good-deal-longer-than-the-line-of-the-card-it-is-shown-in/limits.ts\n@@ -0,0 +1,2 @@\n+export const LIMIT = 10;\n+// A line that is long enough to need a second line in the card, because nothing of a request may end outside of it.\n\\ No newline at end of file\n";

const nothing = () => {};
const base = {
  requester: "OMP",
  workspace: { name: "aidex", path: "~/projects/aidex" },
  autoFocus: false,
  onApprove: nothing,
  onDeny: nothing,
} satisfies Partial<ApprovalCardProps>;

const run: ApprovalCardProps = {
  ...base,
  requestId: "run",
  action: "Run a command",
  effect: "It runs on this computer and can change files.",
  scope: "once",
  sections: [{ title: "Command", text: "bun run --cwd packages/ui test" }],
  details: [{ label: "Network", value: "Can reach the internet" }],
};
const edit: ApprovalCardProps = {
  ...base,
  requestId: "edit",
  action: "Change 1 file",
  effect: "It writes to files in this project.",
  scope: "session",
  files: [{ path: "src/limit.ts", patch: PATCH }],
};

/** What the live request asks for, one after the other under the same id. */
const COMMANDS = ["bun run --cwd packages/ui test", "rm -rf packages/ui/dist"];
const LIMIT: ApprovalFile = { path: "src/limit.ts", patch: PATCH };
const CHANGES: readonly (readonly ApprovalFile[])[] = [
  [LIMIT],
  [{ path: "src/limit.ts", patch: null, note: "The change is still being written." }],
  [LIMIT],
  [LIMIT, { path: "src/list.ts", patch: PATCH_TWICE }],
  [LIMIT],
];

/** A request that appears on a button press, and what was decided about it. */
function LiveRequest() {
  const [request, setRequest] = useState(0);
  const [version, setVersion] = useState(0);
  const [shown, setShown] = useState<"command" | "files">();
  const [decisions, setDecisions] = useState<string[]>([]);
  const decide = (decision: string) => {
    setDecisions((current) => [...current, decision]);
    setShown(undefined);
  };
  const ask = (kind: "command" | "files") => {
    setRequest((current) => current + 1);
    setVersion(0);
    setShown(kind);
  };
  return (
    <Section title="Live request">
      <Stack direction="row" gap={2} align="center">
        <Button onClick={() => ask("command")}>Ask to run a command</Button>
        <Button onClick={() => ask("files")}>Ask to change a file</Button>
        <Button onClick={() => setVersion((current) => current + 1)}>Change the request</Button>
        <Text tone="muted">
          Decisions: <span data-testid="decisions">{decisions.join(", ") || "none"}</span>
        </Text>
      </Stack>
      {shown ? (
        <ApprovalCard
          {...(shown === "command"
            ? { ...run, sections: [{ title: "Command", text: COMMANDS[version % COMMANDS.length] }] }
            : { ...edit, files: CHANGES[version % CHANGES.length] })}
          requestId={`live-${request}`}
          autoFocus
          onApprove={() => decide("approved")}
          onDeny={() => decide("denied")}
        />
      ) : null}
    </Section>
  );
}

/**
 * A request of which only the start has arrived. The rest can be asked for again: that fails first, and then
 * works.
 */
function PartialRequest() {
  const [tries, setTries] = useState(0);
  const [isRetrying, setIsRetrying] = useState(false);
  const retry = () => {
    setIsRetrying(true);
    window.setTimeout(() => {
      setTries((current) => current + 1);
      setIsRetrying(false);
    }, 200);
  };
  return (
    <Section title="Partial request">
      <ApprovalCard {...run} requestId="loading" sections={[]} missing={{ reason: "Loading the whole request" }} />
      <ApprovalCard
        {...run}
        requestId="partial"
        action="Run another command"
        sections={tries < 2 ? [] : run.sections}
        missing={
          tries < 2
            ? { reason: "The rest of this request did not load. You can approve it once all of it is shown.", onRetry: retry, retrying: isRetrying }
            : undefined
        }
      />
    </Section>
  );
}

/** Takes its content off the page and puts the same elements back, as React's Strict Mode does with new ones. */
function PutBack({ children }: { children: ReactNode }) {
  const [step, setStep] = useState(0);
  useEffect(() => {
    if (step < 2) setStep(step + 1);
  }, [step]);
  return <Activity mode={step === 1 ? "hidden" : "visible"}>{children}</Activity>;
}

/** Tests break the diff view on purpose. That is not to take the rest of the page away. */
class NothingOnError extends Component<{ children: ReactNode }, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  render() {
    return this.state.failed ? null : this.props.children;
  }
}

const DiffPutBack = lazy(async () => {
  const { default: ApprovalDiff } = await import("../../../src/chat/ApprovalDiff");
  return {
    default: () => (
      <PutBack>
        <ApprovalDiff patch={PATCH} lines={6} onShown={nothing} />
      </PutBack>
    ),
  };
});

function Questions() {
  const [answers, setAnswers] = useState<QuestionAnswers>();
  const questions: Question[] = [
    {
      text: "Where should the limit live?",
      options: [
        { label: "In settings", description: "People can change it." },
        { label: "In the code", description: "It stays the same for everyone." },
      ],
      allowOther: true,
    },
    { text: "Which checks should run?", multiple: true, options: [{ label: "Types" }, { label: "Tests" }, { label: "Build" }] },
    { text: "What should the setting be called?" },
  ];
  return (
    <Section title="Questions">
      <QuestionCard requestId="live" questions={questions} status={answers ? "answered" : "asked"} answers={answers} onAnswer={setAnswers} onCancel={nothing} />
      <QuestionCard requestId="one" questions={[{ text: "Which name should the branch have?" }]} error="The answer could not be sent. Try again." onAnswer={nothing} />
      <QuestionCard requestId="old" questions={[questions[0]]} unavailable="The agent stopped, so this question needs no answer any more." onAnswer={nothing} />
      <QuestionCard requestId="skipped" questions={[questions[0]]} status="cancelled" onAnswer={nothing} />
    </Section>
  );
}

const CHECKS: Question = { text: "Which checks should run?", multiple: true, options: [{ label: "Types" }, { label: "Tests" }], allowOther: true };

/** An answer that is on its way until a button press says that it got lost, and what was sent. */
function SentQuestion() {
  const [sent, setSent] = useState<QuestionAnswers[]>([]);
  const [state, setState] = useState<"asked" | "sending" | "lost">("asked");
  return (
    <Section title="Sent questions">
      <Stack direction="row" gap={2} align="center">
        <Button onClick={() => setState("lost")}>Lose the answer</Button>
        <Text tone="muted">
          Sent: <span data-testid="sent">{JSON.stringify(sent)}</span>
        </Text>
      </Stack>
      <QuestionCard
        requestId="sent"
        // The same question twice: each keeps its own answer.
        questions={[CHECKS, CHECKS]}
        busy={state === "sending"}
        error={state === "lost" ? "The answer could not be sent. Try again." : undefined}
        onAnswer={(answers) => {
          setSent((current) => [...current, answers]);
          setState("sending");
        }}
        onCancel={nothing}
      />
      <QuestionCard requestId="busy" questions={[CHECKS]} busy onAnswer={nothing} onCancel={nothing} />
    </Section>
  );
}

const PLAN = `# Move the limit into settings

1. Add \`limit\` to the settings file.
2. Read it in \`isFull\`.
3. Show it on the settings page.

## Checks

${Array.from({ length: 24 }, (_, index) => `- Case ${index + 1}: a list with ${index} items`).join("\n")}`;

export function Requests() {
  return (
    <>
      <LiveRequest />
      <Section title="Programs">
        <ProgramList
          label="Files that would run"
          programs={[
            { kind: "Hook", path: ".omp/hooks/pre/bash.ts" },
            { kind: "Extension", path: ".omp/extensions/lint", note: "12 files" },
            { kind: "MCP server", path: ".mcp.json", name: "notes", command: "python3 server/notes.py \u202Eyp.txt" },
          ]}
        />
      </Section>
      <Section title="Approvals">
        <ApprovalCard {...run} expiresAt={Date.now() + 4 * 60_000} />
        <ApprovalCard {...edit} />
        <ApprovalCard {...run} requestId="large" complete={false} />
        <ApprovalCard {...run} requestId="late" expiresAt={Date.now() - 1000} />
        <ApprovalCard {...run} requestId="busy" busy />
        <ApprovalCard {...run} requestId="error" error="The answer did not arrive. Try again." />
        <ApprovalCard {...run} requestId="gone" unavailable="The agent stopped, so this request is no longer valid." />
        <ApprovalCard
          {...run}
          requestId="hidden"
          workspace={{ name: "aidex", path: "~/projects/my  aidex" }}
          sections={[{ title: "Command", text: "echo safe \u202Etxt.exe" }]}
          warnings={["This address can be mistaken for another one. It leads to g[U+0456]thub.com."]}
          raw={{ text: `{\n  "tool": "shell_exec"${"\n".repeat(41)}}` }}
        />
        <ApprovalCard {...run} requestId="long" sections={[{ title: "Command", text: LONG_COMMAND }]} warnings={["It deletes the build folder."]} />
        <ApprovalCard
          {...edit}
          requestId="files"
          action="Change 4 files"
          files={[
            { path: "src/a-file-with-a-name-that-is-a-good-deal-longer-than-the-line-of-the-card-it-is-shown-in/limits.ts", patch: PATCH_NEW },
            { path: "src/list.ts", patch: PATCH_TWICE },
            { path: "run.sh", patch: PATCH_WITH_MODE },
            { path: "logo.png", patch: null, note: "Binary file, so there is no text to compare." },
          ]}
        />
        <Stack gap={1}>
          <ApprovalCard {...run} requestId="approved" status="approved" />
          <ApprovalCard {...edit} requestId="denied" status="denied" />
          <ApprovalCard {...run} requestId="expired" status="expired" />
        </Stack>
      </Section>
      <PartialRequest />
      <Section title="Diff put back">
        <NothingOnError>
          <Suspense>
            <DiffPutBack />
          </Suspense>
        </NothingOnError>
      </Section>
      <Questions />
      <SentQuestion />
      <Section title="Plans">
        <PlanCard
          markdown={PLAN}
          actions={
            <>
              <Button variant="primary">Implement</Button>
              <Button>Implement in a new chat</Button>
            </>
          }
        />
        <PlanCard markdown={"# Add a test\n\nOne test for a full list."} status="completed" />
        <PlanCard markdown={"# First idea\n\nCount the items on every call."} status="superseded" />
      </Section>
    </>
  );
}
