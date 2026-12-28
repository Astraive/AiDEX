# Workspace feature

Screens for finding, adding, and inspecting projects (workspaces in AiDEX Core). Everything is composed from `@aidex/ui`; the feature has no styles of its own. Every screen reads and writes through AiDEX Core.

## Routes

| Route | Page | What it shows |
| --- | --- | --- |
| `workspaces` | `WorkspacesPage` | Searchable list of the projects. Opening a row selects the project. Removing asks in a confirmation dialog (a failure shows inside it; project files are kept), then moves focus to the row that took its place, or to the page title once none is left (`useRemovalFocus`). |
| `workspace-create` | `CreateWorkspacePage` | Register a project folder. |
| `workspace` (id = workspace id) | `LiveWorkspacePage` | Overview, files, Git, environment, sessions, and project memory, bound to `route.tab`. |

`openFile.ts` holds the file `LiveWorkspacePage` shows and the line its preview starts at, kept as one value so opening another file (from the Files tab, a search hit, or the Git tab) starts at its own line.
