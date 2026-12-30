import { ContextMeter, QueueList, RunStatus, SubagentList, TodoList, UsageLine } from "../../../src/chat";
import { Button, Stack } from "../../../src/primitives";
import { Section } from "./Section";

const nothing = () => {};

export function Progress() {
  return (
    <>
      <Section title="Status">
        <Stack gap={2}>
          <RunStatus state="working" label="Working" elapsed="1m 05s" actions={<Button size="sm">Stop</Button>} />
          <RunStatus state="waiting" label="Waiting for your answer" elapsed="12s" actions={<Button size="sm">Stop</Button>} />
          <RunStatus state="away" label="Still working" detail="What it does is not shown here." actions={<Button size="sm">Show again</Button>} />
          <RunStatus
            state="lost"
            label="The connection is lost"
            detail="The work goes on without it. Trying again in 8 seconds."
            actions={<Button size="sm">Connect now</Button>}
          />
        </Stack>
      </Section>
      <Section title="Tasks">
        <TodoList
          defaultExpanded
          phases={[
            {
              name: "Prepare",
              items: [
                { text: "Read the limit code", status: "completed" },
                { text: "Ask about the settings file", status: "abandoned" },
              ],
            },
            {
              name: "Change",
              items: [
                { text: "Move the limit into settings", status: "in_progress" },
                { text: "Update the settings page", status: "blocked" },
                { text: "Add tests", status: "pending" },
              ],
            },
          ]}
        />
      </Section>
      <Section title="Agents">
        <SubagentList
          defaultExpanded
          onOpen={nothing}
          agents={[
            { id: "1", name: "Explorer", status: "running", description: "Find every use of the limit", activity: "Reading src/queue.ts", toolCalls: 12, tokens: 48_200 },
            { id: "2", name: "Reviewer", status: "completed", description: "Check the change", toolCalls: 1, tokens: 9_100, durationMs: 42_000 },
            { id: "3", name: "Tester", status: "failed", description: "Run the tests" },
            { id: "4", name: "Writer", status: "pending", description: "Update the notes" },
            { id: "5", name: "Planner", status: "cancelled", description: "Plan the next step" },
          ]}
        />
        <SubagentList agents={[{ id: "1", name: "Explorer", status: "completed" }]} />
      </Section>
      <Section title="Waiting messages">
        <QueueList
          messages={[
            { id: "1", kind: "steer", text: "Use the settings file from the project" },
            { id: "2", kind: "queue", text: "Then write a short note about the change that is a good deal longer than the space this list has in one line" },
          ]}
          onSendNow={nothing}
          onEdit={nothing}
          onRemove={nothing}
        />
      </Section>
      <Section title="Usage">
        <Stack direction="row" gap={5} align="center" wrap>
          <ContextMeter used={24_000} limit={200_000} showPercent />
          <ContextMeter used={166_000} limit={200_000} showPercent />
          <ContextMeter used={195_000} limit={200_000} showPercent />
          <ContextMeter used={24_000} limit={undefined} showPercent />
          <UsageLine inputTokens={12_400} outputTokens={1_240} />
        </Stack>
      </Section>
    </>
  );
}
