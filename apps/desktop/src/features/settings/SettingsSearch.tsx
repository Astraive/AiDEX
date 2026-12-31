import { useState, type ReactNode } from "react";
import { SearchField, Text } from "@aidex/ui/primitives";
import { SidebarGroup, SidebarLink } from "@aidex/ui/shell";
import { settingsSections } from "../../app/features";
import { useNavigation } from "../../app/providers/navigation";
import { searchSettings } from "./search";

/**
 * The search of the settings. While it holds words, the matching settings take the place of the
 * sections; picking one opens its section.
 */
export function useSettingsSearch(): { field: ReactNode; results: ReactNode | null } {
  const { replace } = useNavigation();
  const [query, setQuery] = useState("");
  const searching = query.trim() !== "";
  const matches = searchSettings(query, settingsSections);
  const open = (id: string) => {
    const section = settingsSections.find((candidate) => candidate.id === id);
    if (section) replace(section.route);
    setQuery("");
  };
  const field = (
    <SearchField
      label="Search settings"
      placeholder="Search settings"
      autoComplete="off"
      spellCheck={false}
      value={query}
      onChange={(event) => setQuery(event.target.value)}
      onKeyDown={(event) => {
        if (event.key === "Escape" && query) {
          event.stopPropagation();
          setQuery("");
        }
        if (event.key === "Enter" && matches[0]) open(matches[0].section);
      }}
    />
  );
  const results = searching ? (
    <SidebarGroup title="Results">
      {matches.map(({ section, title }) => {
        const owner = settingsSections.find((candidate) => candidate.id === section);
        const label = owner && owner.label !== title ? `${title} · ${owner.label}` : title;
        const Icon = owner?.Icon;
        return (
          <SidebarLink key={`${section}:${title}`} label={label} icon={Icon ? <Icon /> : undefined} onSelect={() => open(section)} />
        );
      })}
      {matches.length === 0 ? <Text tone="muted">No setting matches.</Text> : null}
    </SidebarGroup>
  ) : null;
  return { field, results };
}
