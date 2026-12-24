// Both patterns match whole strings first, so nothing inside one is touched. An unfinished string or comment runs
// to the end of the text: a match never fails halfway, which keeps the time in proportion to the length.
const STRING = /"[^"\\]*(?:\\[^]?[^"\\]*)*(?:"|$)/.source;
const COMMENT = new RegExp(`${STRING}|//[^\\n\\r]*|/\\*[^]*?(?:\\*/|$)`, "g");
const LAST_COMMA = new RegExp(`${STRING}|,(?=\\s*[}\\]])`, "g");

const keepStrings = (match: string) => (match.startsWith('"') ? match : " ");

/** Turns the JSON that VS Code reads, with comments and a comma after the last item, into plain JSON. */
export const plainJson = (text: string): string => text.replace(COMMENT, keepStrings).replace(LAST_COMMA, keepStrings);
