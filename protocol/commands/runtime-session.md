# `runtime.session.*`

The open session of a conversation on an external runtime: messages for the turn
that runs, its end, answers to its questions, and the model and effort in use.
Only OMP keeps a session open so far. The runtimes themselves are in
[runtime.md](runtime.md), and a conversation, its runs and its approvals are in
[conversation.md](conversation.md).

Transport, error codes and the other domains are in [README.md](README.md).

| Method | Params | Result |
| --- | --- | --- |
| `runtime.session.get` | `{session_id}` | `RuntimeSession`; works for every conversation |
| `runtime.session.commands` | `{session_id}` | `{commands: [RuntimeCommand]}`; the commands a message can start with |
| `runtime.session.send` | `{session_id, content, command_id}` | `Run`; starts a turn, as `message.send` does |
| `runtime.session.steer` | `{session_id, content, command_id}` | `Run`; the running turn gets the message at its next step |
| `runtime.session.queue` | `{session_id, content, command_id}` | `Run`; the message follows once the running turn has nothing more to do |
| `runtime.session.compact` | `{session_id, instructions?, command_id}` | `Run`; the runtime goes on with a summary of the conversation. `instructions` say what the summary has to keep |
| `runtime.session.interrupt` | `{session_id, run_id?}` | `{run, messages: [text]}`; ends the running turn and gives back the messages it did not take up |
| `runtime.session.answer` | `{session_id, request_id, reply}` | `Run`; answers or dismisses an open question |
| `runtime.session.set_model` | `{session_id, model_id}` | `RuntimeSession`; from the next model call on, also in the running turn. `default` is the runtime's own choice, which OMP takes only while no turn runs (`model_invalid`) |
| `runtime.session.set_effort` | `{session_id, effort}` | `RuntimeSession`; as `set_model` |

## Types

- `RuntimeSession` is `{runtime_id, run, capabilities, model_id, effort, steering, queued, questions}`.
  - `runtime_id` is `null` for a conversation AiDEX answers itself.
  - `run` is the conversation's active `Run`, or `null`.
  - `capabilities` is `{live_session, steer, queue, questions, interrupt, set_model, efforts, commands, compact, images, fork}`. Everything is a boolean but `efforts`, which lists what `set_effort` takes, lowest first. The list is that of the model in use, and it is empty until the runtime has run for this conversation.
  - `steer`, `queue`, `set_model` and `efforts` turn `false` (empty) once the version of the runtime in use has said that it does not know the action, which is then refused with `unsupported`.
  - `compact` is `true` once the runtime has listed that command, so not before it has run since the daemon started.
  - `images` says that `message.send` takes images (see below), and turns `false` when the model in use does not read them.
  - `fork` says that `conversation.fork` also copies what the runtime itself knows of the conversation, such as the outputs it saved.
  - `effort` is the one in use, or the one chosen for the next turn, or `null`.
  - `steering` and `queued` are the messages that wait, in their order.
  - `questions` are the ones nobody answered yet: `[{request_id, questions}]`, with `questions` as in the event `agent.question`.
- `reply` is `{type: "answers", answers: [{id, selected: [label], text?}]}` with one answer for each question of the request, or `{type: "cancelled"}`. An answer selects offered options (at most one unless the question is `multiple`), or has `text`, or both.
- `RuntimeCommand` is `{name, aliases?, description?, input_hint?}`. `name` is without the slash, `aliases` are other names for it, and `input_hint` says what to write after it. A field without a value is left out.
- `Run` is described in [conversation.md](conversation.md).

## Messages during a turn

A message that steers a turn arrives after the tool call the agent is working on.
When several wait, the agent takes up one at each step, in the order they were
given. Queued messages follow when the turn would end otherwise, also one by one
and after every message that steers. All of this is one run. In the saved
conversation every message stands where the agent took it up, between the parts of
the reply.

`command_id` is a new id for every message (1-128 characters). The same call
again gives the message once, as long as the run is active. A message has text,
at most 256 KiB. At most 50 messages, 640 KiB together, wait for one turn
(`runtime_busy`).

A message is also accepted while the run starts or waits for an approval, before
the runtime has seen it. If the runtime refuses it later, an `agent.notice` says
so with its text (at most 16 KiB of it), and it no longer waits. A model that is
chosen meanwhile and refused later is put back to the one before, with a notice too.

What waits is announced as `agent.queue`, and is never saved. A client that was
not connected reads it, and the open questions, with `runtime.session.get`. Only
`runtime.session.interrupt` gives waiting messages back. When a run fails, or ends
in any other way before the agent took them up, they are dropped and are no part
of the conversation. A client that offers to send them again keeps them from the
last `agent.queue`.

`runtime.session.interrupt` answers within about two seconds. The agent's
commands have ended by then, the run is `cancelled`, and the process stays open
for the next turn. When the agent does not stop by itself, its process is ended,
and the next turn opens the same conversation in a new one. With `run_id` it ends
only that run. `run.cancel` also ends a turn, but it ends the process and returns
no messages.

## Commands

A message given with `runtime.session.send` that starts with `/` and the name of a
listed command runs it, and what it prints is the reply. A message with any other
name is a text for the agent. A command is a turn of its own: do not steer with one
or queue it, because the runtime takes it for a text or refuses it. If the runtime
had to read what was said without it first, it does not run the command, and an
`agent.notice` asks to send it again.

A runtime tells its commands when it starts. Before the first turn of a
conversation the list has only the runtime's own commands, those of every
conversation, and it is empty when the runtime has not run since the daemon started. OMP lists its own commands
and those of its skills, the user and a trusted project. The ones that change the
model or the effort are missing, because the methods above do that, and so are
those that would move the conversation to another folder or delete it (`move`,
`wt`, `session`).

`runtime.session.compact` runs the command `compact`, in a turn of its own like any
other command. The runtime then goes on with the summary, and the conversation keeps
every message. While another turn runs it is refused like `runtime.session.send`.

## Images

A runtime with the capability `images` gets the images of a message sent with
`message.send` (attachments, see [conversation.md](conversation.md)), at most 15 MB
of them. Other files are refused with `attachments_unsupported`. A message that
steers a turn or waits for it has no images.

Whether the model reads images is known once the runtime has run with it. A message
with images is refused then (`attachments_unsupported`). Before that the run fails
with `images_unsupported` as soon as the runtime has said so, and before the model
gets anything. When only earlier messages had images, the turn goes on without them,
and an `agent.notice` says so.

## Approvals and questions

Before a tool runs, the runtime asks as the conversation's permission mode says
(see [conversation.md](conversation.md)). A request pauses the run at
`waiting_approval` and is decided with `approval.respond`. For OMP the
`arguments` of the approval are `{request, tool_call_id?, arguments?}`: `request`
is OMP's own text, and the other two are there only when it is certain which tool
call it is about. A client shows them as they are. With `auto_accept_edits` AiDEX
answers for edits of ordinary files in the workspace. A person still decides about
deletions, files that decide what runs later (such as `.git` or `.vscode`), and
every edit AiDEX is not certain about. The agents OMP starts itself (subagents)
run their tools without asking.

A question comes from the agent, or from the runtime or one of its extensions. It
is announced as `agent.question`, and the run stays `running` while it is open. An
answer that does not fit is refused, and the question stays open. OMP's agent
cannot go on without an answer: when its question is dismissed, the turn ends as
`cancelled`, and the messages that waited are dropped with a notice. A dismissed
question of an extension does not end the turn. When nobody answers for ten
minutes, OMP is stopped and the run fails.

A question is closed once it is answered, once the runtime withdraws it, and at
the latest when its run ends, which sends `agent.question` with `cancelled`.

Neither outlives the daemon or the vault session. The run is `interrupted` then,
its approval is `expired`, and `run.resume` lets the runtime ask again.

## How long a session stays open

The daemon keeps at most three processes open between turns, and ends one that
nobody used for ten minutes. All of them end when the vault locks, when the drive
goes offline or is removed, and at an emergency stop. Nothing is lost: the next
message opens the saved conversation again. A conversation the runtime cannot
open again is never replaced by an empty one. A resumed run answers
`resume_unavailable` and stays `interrupted`, and a new message starts over with
everything that was said so far.

## Errors

Besides the errors of a conversation that does not exist or cannot be read:

| `data.reason` | Code | When |
| --- | --- | --- |
| `unsupported` | `unavailable` | The conversation's runtime keeps no session open, or does not offer this |
| `no_running_turn` | `conflict` | There is no turn to steer, queue for or interrupt |
| `delivery_unknown` | `conflict` | The runtime did not answer in time whether it takes the message, and it can still do so. The same `command_id` does not give it again; `agent.queue` or the conversation shows it when it was taken |
| `question_closed` | `conflict` | The question was answered or withdrawn, or its run ended |
| `conflict` | `conflict` | `command_id` was used for another message |
| `emergency_stop` | `policy_denied` | An emergency stop is in effect, so no message is taken until `emergency.resume` |
| `runtime_busy` | `conflict` | Too many messages wait, or the same call is still being worked on |
| `effort_unsupported`, `model_invalid` | `invalid_argument` | The model in use does not have this effort, or the runtime does not know this model |
| `invalid_request` | `invalid_argument` | Empty or too long, or the reply does not fit what was asked |

`runtime.session.send` has the errors of `message.send`, and all methods have those
of [runtime.md](runtime.md). `runtime.session.get` does not count as vault use.
