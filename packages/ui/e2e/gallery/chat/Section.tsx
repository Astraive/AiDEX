import { useId, type ReactNode } from "react";
import { Heading, Stack } from "../../../src/primitives";

export function Section({ title, children }: { title: string; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id}>
      <Stack gap={3}>
        <Heading level={2} size="title" id={id}>
          {title}
        </Heading>
        {children}
      </Stack>
    </section>
  );
}
