# `scm.*`

Source control in a workspace for the local user: what changed, staging by file
or hunk, commits, branches, and remotes.

Transport, error codes and the other domains are in [README.md](README.md).

Every method also takes `workspace_id?` (an id or name; default: the selected
workspace).

| Method | Params | Result |
| --- | --- | --- |
| `scm.status` | `{offset?, limit?}` | `{state: RepositoryState, upstream, ahead, behind, operation: "merge"\|"rebase"\|"cherry_pick"\|"revert"\|"bisect"\|null, entries: [StatusEntry...], offset, total, next_offset, staged, unstaged, conflicted, identity: {name, email}\|null, skipped_hooks: [name...]}`; `staged`, `unstaged` and `conflicted` count entries; `identity` is who a commit is by without `author`, `null` when the repository sets none |
| `scm.diff` | `{target: DiffTarget, ignore_whitespace?, offset?, limit?, digest?}` | `{base, base_name, head, files: [FileChange...], offset, total, next_offset, digest, truncated}`; `truncated` when there are more files than AiDEX reads |
| `scm.diff_file` | `{target: DiffTarget, path, orig_path?, ignore_whitespace?, offset?, limit?, digest?}` (`orig_path` of a renamed or copied file; `offset` and `limit` in bytes, default 256 KiB, at most 512 KiB) | `{path, orig_path, digest, text, offset, next_offset, total_bytes, additions, deletions, binary, too_large, edited_later, hunks: [{index, old_start, old_lines, new_start, new_lines}...]}` |
| `scm.stage` | `{expected: RepositoryState, paths?: [path...], hunks?: HunkSelection, all?, mark_resolved?}` (exactly one of `paths`, `hunks` and `all`; a path may be a folder; `mark_resolved` also stages files that had merge conflicts) | `{state, skipped_repositories: [path...]}`; an untracked repository in a staged folder is left out and named, because this one could only record which commit it is at, not its files |
| `scm.unstage` | as `scm.stage` | `{state}`; the files stay as they are |
| `scm.commit` | `{expected: RepositoryState, message, author?: {name, email}, allow_detached?}` | `{oid, state, skipped_hooks}` |
| `scm.branches` | `{remote?, offset?, limit?}` (`remote` also lists the branches of remotes as of the last fetch) | `{current, default_base, branches: [Branch...], offset, total, next_offset, truncated, remotes: [{name, fetch_url, push_url}...]}`, latest commit first; URLs come without credentials and are `null` when the repository's settings leave open where the remote leads |
| `scm.switch` | `{expected: RepositoryState, branch}` (a local branch) | `{state, previous}` |
| `scm.create_branch` | `{expected: RepositoryState, name, start?, switch?}` (`start` is a branch or commit and defaults to the current commit, `switch` to `true`) | `{state, branch, oid}` |
| `scm.fetch` | `{remote, url}` (`url` is the `fetch_url` of `scm.branches`) | `{remote, url, updated: [{name, before, after}...], total}`; `before` is `null` for a new branch, `after` for one that is gone; at most 500 are listed |
| `scm.push_preview` | `{branch?, remote?, remote_branch?}` (defaults: the current branch, the remote git would use, the same name) | `{digest, remote, url, branch, remote_branch, oid, remote_oid, ahead, behind, commits: [{oid, subject, author, committed_at}...], set_upstream, skipped_hooks}`; the latest 50 of the `ahead` commits, and `remote_oid` as of the last fetch |
| `scm.push` | `{branch, remote, remote_branch, digest}` (all from `scm.push_preview`) | `{remote, url, branch, remote_branch, oid, upstream_set}` |

`RepositoryState` is `{head: oid|null, branch: name|null, index_digest}`: the commit, the branch, and a digest of everything staged. A client passes back the one it showed. When HEAD, the branch or the staged changes differ by then, the call is refused as `stale` and changes nothing. Every change answers with the state after it.

The check guards against what happened before the call. Another program can still change the repository while the call runs. A commit holds only what was checked, whatever is staged meanwhile, and a branch that moved meanwhile is left alone. The exception is a commit that ends a merge, a squashed merge, a cherry-pick or a revert: git makes it from the index as it is at that moment.

`DiffTarget` is `{kind: "unstaged"}` (the files against the index, with untracked files), `{kind: "staged"}`, `{kind: "branch", base?}` (the commits since the branch left `base`, by default `default_base`), `{kind: "commit", rev}` (against its first parent), or `{kind: "turn", session_id, run_id}` (what a turn of a conversation changed, from its checkpoints; `run_id` is the run that answered the message, and the runs it started count too). `base`, `rev` and the `start` of a new branch take every name `scm.branches` lists, a tag, or a commit such as an id or `HEAD~2`. A name that is both a branch and a tag means the branch; `refs/tags/<name>` means the tag.

`StatusEntry` is `{path, orig_path, kind: "ordinary"|"renamed"|"copied"|"unmerged"|"untracked", index, worktree, submodule, selectable}` with git's status letters, `.` for unchanged. A folder with nothing but untracked files is one entry. `submodule` marks another repository inside this one, whether it is a submodule or untracked.

`FileChange` is `{path, orig_path, kind: "added"|"modified"|"deleted"|"renamed"|"copied"|"type_changed"|"conflicted"|"untracked", additions, deletions, binary, submodule, selectable, edited_later}`; `additions` and `deletions` are `null` for binary and very large files. `edited_later` is only set for a turn: a checkpoint holds a file as it was before a change, so when something else edited the file since, the change is shown up to the file as it is now.

`selectable` is `false` when calls cannot name the path: its name holds a character that paths in a workspace leave out (such as `:` or a tab), its folder leads outside the workspace or is a file by now, or it is an untracked repository. `scm.diff_file` does not show such an entry, and it is only staged or unstaged with `all` or its folder; an untracked repository is never staged.

`Branch` is `{name, remote, current, oid, subject, committed_at, upstream, ahead, behind, upstream_gone}`; times are Unix seconds. A subject or author longer than 512 bytes is cut and ends in `…`.

`HunkSelection` is `{path, digest, indices}`: the `digest` of the `scm.diff_file` patch (target `unstaged` to stage, `staged` to unstage) and the `index` of each hunk, ascending. `hunks` is empty when only the whole file can be staged: a new, deleted, renamed, binary or very large file, a link, a submodule, a conflict, or a patch without whitespace changes.

Lists hold up to `limit` entries (default 500, at most 2000) and fewer when they are long; `next_offset` is `null` at the end. To read on, pass `offset: next_offset` and the `digest` of the page before: a diff that changed in between is refused as `stale`. The parts of a patch are put together in order; `text` is empty when the patch is `too_large` (more than 8 MiB) and only has the header lines when it is `binary`. The patch of a conflicted file compares with both sides at once. `additions` and `deletions` are `null` for binary files, conflicts and patches too large to read.

## What runs

Git runs as it does for the `git.*` tools (`crates/tools/README.md`): with fixed arguments, in the sandbox except for `scm.fetch` and `scm.push`, and without the user's own git settings (`~/.gitconfig`). The working tree is always the workspace, whatever the repository's settings say. Reads run no program the repository names. Repository hooks never run; `skipped_hooks` names the ones a commit or push left out, so that a client can say so. AiDEX configures no credential helper: a fetch or push over HTTPS uses a git credential from the vault, if there is one for that address.

`scm.push` sends exactly the commit that was previewed and never overwrites commits of the remote. A push of a branch without an upstream makes the remote's branch its upstream. `scm.fetch` changes only `refs/remotes/` and tags, never a local branch or file. Both are refused when the settings define a group of remotes with the remote's name, because git would contact the group. Both are refused while offline mode is on, and turning it on ends the ones that were started, also before they connect.

Everything but the reads is submitted to the execution broker as the local user, so policy, the emergency stop and the event log apply (session ids `ses_source_control` and `ses_source_control_remote`). Policy judges a fetch and a push by the address they go to, so a server that sends git on to another address is refused (`unclear_destination`). Where policy asks for an approval, the call itself is that approval; what policy denies is refused. The tools behind these methods are not in `tool.list` and `tool.invoke` refuses them.

`scm.fetch` and `scm.push` can run for up to 10 minutes. Requests on a connection are handled in order, so a client sends them on a connection of their own.

## Errors

Refusals carry `data.reason`:

| Code | `data.reason` |
| --- | --- |
| `conflict` | `stale`, `no_changes`, `conflicted`, `uncommitted_changes`, `would_overwrite` (files that are not committed are in the way, ignored ones too; the message names them), `detached_head`, `commits_without_branch`, `operation_in_progress`, `branch_exists` (or one whose name is in the way: `a` and `a/b` cannot both exist), `branch_in_use` (another working tree of the repository has it checked out), `destination_changed`, `plan_mismatch` (the remote's settings changed during the call), `nothing_to_push`, `push_rejected` |
| `not_found` | `branch_not_found`, `revision_not_found`, `no_base`, `remote_not_found`, `turn_not_found`, `not_a_repository` |
| `invalid_argument` | `invalid_input`, `identity_unknown` (pass `author`), `hunks_not_selectable`, `nested_repository` (the path is an untracked repository), `too_large` (more changed files than AiDEX reads) |
| `permission_denied` | `git_refused` (the repository's settings name a program or lead a transfer elsewhere), `unclear_destination`, `sign_in_required`, `escapes_root` (the path's folder leads outside the workspace) |
| `policy_denied` | `policy_denied`, `emergency_stop` |
| `unavailable` | `offline`, `remote_unreachable`, `timed_out`, `cancelled`, `sandbox_required` |

A failure of git itself is `internal` with reason `process_failed` and git's message. A crash of AiDEX during a change is `internal` with reason `crashed`: what the change did until then is unknown, so a client looks at the state again.
