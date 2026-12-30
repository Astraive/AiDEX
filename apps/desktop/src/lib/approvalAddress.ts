// Where a request leads: the address of a push or of a web page, and what can be mistaken about it.
import { visibleHost, visibleName } from "@aidex/ui/visible-text";

export type ShownAddress = { section: { title: string; text: string }; warnings: string[] };

/** An address the request reaches, with a warning when it can be mistaken for another one. */
export function readAddress(text: string, host: string | null, trimmed: boolean): ShownAddress {
  const shown = visibleName(text);
  // `git@github.com@other.example:app` names a user "git@github.com" on other.example.
  const [, scheme, rest] = text.match(/^([a-z][a-z\d+.-]*:\/\/)?([^]*)$/i)!;
  const users = host === null ? 0 : rest.split(scheme ? "/" : ":")[0].split("@").length - 1;
  const misleading = shown !== text || /\s{2}/.test(text) || users > 1 || (host !== null && !/^[\w.:-]+$/.test(host));
  const target = host === null ? "" : ` It leads to ${visibleHost(host)}.`;
  return {
    section: { title: trimmed ? "Address (cut short)" : "Address", text: shown },
    warnings: misleading ? [`This address can be mistaken for another one.${target}`] : [],
  };
}

/**
 * Where a push without a server goes: a path, which on Windows can name a computer on the network. Windows
 * reads more slashes than needed like two, but three after `file:` begin a path on this computer.
 */
export function localPlace(address: string): string {
  const server = address.match(
    /^(?:file:(?:[\\/]{2}|[\\/]{4,})|[\\/]{2,})(?:[?.][\\/]+UNC[\\/]+)?([^\\/?.][^\\/]*)/i,
  )?.[1];
  return server ? `a shared folder on ${visibleHost(server)}` : "a folder";
}
