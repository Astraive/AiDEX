export type SpaceInstructionsProps = { text: string };

/** The first lines of a space's instructions, as they were written. The settings show all of them. */
export function SpaceInstructions({ text }: SpaceInstructionsProps) {
  return (
    <p dir="auto" className="line-clamp-8 text-sm leading-relaxed whitespace-pre-line text-muted-foreground wrap-anywhere">
      {text}
    </p>
  );
}
