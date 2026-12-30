// What the settings hold, so a search by the name of a setting finds its section. Each entry is
// something the section shows; `search.test.ts` checks that every section is listed.

/** `section` is the id of a row of the settings navigation; `words` are other names for the setting. */
export type SettingEntry = { section: string; title: string; words?: string };

export const SETTING_ENTRIES: readonly SettingEntry[] = [
  { section: "agents", title: "Oh My Pi", words: "omp agent version source sign-in account protocol capabilities" },
  { section: "agents", title: "AiDEX Native", words: "built in agent instructions limits default permission model" },
  { section: "agents", title: "Default agent for new chats", words: "codex claude code runtime" },
  { section: "providers", title: "Add provider", words: "account api key openai anthropic chatgpt sign in runtime" },
  { section: "providers", title: "API keys", words: "replace key credentials connection address" },
  { section: "providers", title: "Provider models", words: "refresh custom models hide favorite" },
  { section: "local-models", title: "Import a model", words: "gguf llama.cpp runtime install" },
  { section: "local-models", title: "Compute and limits", words: "gpu cpu threads context tokens start stop" },
  { section: "security-overview", title: "Emergency stop", words: "stop everything kill halt resume" },
  { section: "security-overview", title: "Offline mode", words: "network internet disconnect" },
  { section: "security-overview", title: "Active runs", words: "cancel running" },
  { section: "security-overview", title: "Audit log", words: "history export events" },
  { section: "security-vault", title: "Secrets", words: "vault api key add replace delete" },
  { section: "security-vault", title: "Lock the vault", words: "passphrase password change unlock" },
  { section: "security-sandbox", title: "Default permission", words: "full access supervised auto accept edits policy" },
  { section: "security-sandbox", title: "Sandbox protections", words: "isolation confinement" },
  { section: "security-approvals", title: "Approval requests", words: "approve deny pending" },
  { section: "appearance", title: "Theme", words: "dark light mode system" },
  { section: "appearance", title: "Accent color", words: "colour" },
  { section: "appearance", title: "Interface scale", words: "zoom size" },
  { section: "appearance", title: "Density", words: "compact comfortable spacious" },
  { section: "appearance", title: "Chat and code text size", words: "font" },
  { section: "appearance", title: "Chat width", words: "layout message spacing" },
  { section: "appearance", title: "Sidebar", words: "width collapse" },
  { section: "appearance", title: "Reduce motion", words: "animation accessibility" },
  { section: "appearance", title: "Keyboard hints" },
  { section: "shortcuts", title: "Keyboard shortcuts", words: "keys hotkeys" },
  { section: "drive", title: "Storage", words: "space capacity usb eject free" },
  { section: "drive", title: "Drive details", words: "root filesystem manifest health" },
  { section: "updates", title: "Version and updates", words: "install package roll back upgrade" },
  { section: "updates", title: "Integrity", words: "signature verify sbom" },
  { section: "diagnostics", title: "Health checks", words: "doctor system information" },
  { section: "diagnostics", title: "Event log", words: "events" },
];

/** A section the search can lead to. */
type Section = { id: string; label: string; group: string };

export type SettingMatch = { section: string; title: string };

const wordsOf = (text: string) => text.toLowerCase().split(/[^\p{L}\p{N}.]+/u).filter(Boolean);

/** "policies" is also "policy". */
const singular = (word: string) => word.replace(/ies$/, "y");

/**
 * Whether `word` starts a word of `text`, also without a plural "s". A two-letter word among others
 * ("sign in") must be a whole word, or it would find every word that begins with it.
 */
function found(word: string, text: readonly string[], among: number): boolean {
  if (word.length === 2 && among > 1) return text.includes(word);
  const stem = word.length > 3 && word.endsWith("s") ? word.slice(0, -1) : word;
  return text.some((candidate) =>
    [candidate, singular(candidate)].some((form) => form.startsWith(stem) || form.startsWith(singular(word))),
  );
}

/**
 * The settings whose title, other names or section match every word of `query`, in the order of the
 * sections. A section that matches by its own name is one result, before the settings in it.
 */
export function searchSettings(
  query: string,
  sections: readonly Section[],
  entries: readonly SettingEntry[] = SETTING_ENTRIES,
): SettingMatch[] {
  const words = wordsOf(query);
  if (!words.length) return [];
  const matches = (text: string) => {
    const candidates = wordsOf(text);
    return words.every((word) => found(word, candidates, words.length));
  };
  return sections.flatMap((section) => {
    const own = matches(`${section.label} ${section.group}`);
    const found = entries.filter(
      (entry) =>
        entry.section === section.id &&
        entry.title !== section.label &&
        matches(`${entry.title} ${entry.words ?? ""} ${section.label}`),
    );
    return [
      ...(own ? [{ section: section.id, title: section.label }] : []),
      ...found.map(({ title }) => ({ section: section.id, title })),
    ];
  });
}
