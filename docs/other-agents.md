# Other agents: where their logs are and what glitchwall would need

Research notes (2026-11-24), read from each project's own source code.

**Status:** readers for Gemini CLI (`gemini_logs.py`, `renderer/src/gemini.rs`) and Codex CLI (`codex_logs.py`,
`renderer/src/codex.rs`) are built and tested against made-up lines (`tests/fixtures/gemini.json`, `codex.json`).
**The feed does not read either agent's folder yet.** Turning them on, and whether they start on or off, is a
separate decision, together with the README and PRIVACY.md listing those folders.
glitchwall needs, per tool call: the tool's name, what it acted on (command, path, query), its output, a
timestamp, and that the log is written while the agent works (so the wall can follow it live).

## Gemini CLI (google-gemini/gemini-cli, read at v0.71.1)

Source: `packages/core/src/services/chatRecordingService.ts`, `chatRecordingTypes.ts`,
`packages/core/src/core/geminiChat.ts`, `packages/core/src/config/storage.ts`.

- **Where:** `~/.gemini/tmp/<project id>/chats/session-<timestamp>-<shortId>.jsonl` (base dir is `~/.gemini`,
  or the OS temp dir if there is no home). Subagents: `chats/<parent session id>/<session id>.jsonl`.
  Older versions wrote one `.json` per session; current code renames those to `.jsonl` on resume.
- **How:** append-only JSONL (`fs.appendFileSync`, one JSON record per line). Sometimes the whole file is
  rewritten atomically (temp file + rename), e.g. on resume of an unreadable file: a follower must handle the
  file shrinking or being replaced.
- **Record kinds per line:**
  - a message: `{id, timestamp, type: user|gemini|info|error|warning, content, ...}`. Gemini messages carry
    `toolCalls: [{id, name, args, result, status, timestamp, agentId?, displayName?, description?, resultDisplay?}]`.
    **The same message id is appended again in full each time it changes** (last one wins).
  - `{"$set": {...}}`: metadata (sessionId, projectHash, startTime, kind main|subagent, summary...)
  - `{"$patch": {...}}`: partial updates (content, toolCalls results by id, removeIds, orderIds)
  - `{"$rewindTo": "<message id>"}`: the user rewound; later messages are dropped
- **Tool call lifecycle:** first written with `status: "scheduled"`, args, no result, as soon as the model asks
  for it (so it survives a crash mid-tool). Written again on completion with `status` success/error/cancelled,
  `result` (function response parts) and `resultDisplay` (what the UI shows; for shell, the output text).
  That maps onto glitchwall's two events: the call (cmd) on first sight, the output (out) on completion.
- **Tool names mapped:** `run_shell_command` (command), `read_file` (file_path), `read_many_files` (include),
  `list_directory` (dir_path), `write_file`, `replace` (edit), `glob` / `grep_search` (pattern, dir_path),
  `google_web_search` (query), `web_fetch` (prompt), `invoke_agent`; bookkeeping tools (`write_todos`,
  `update_topic`, `tracker_*`, plan mode...) are not shown; anything else shows as a generic tool line.
- **Cost to users:** a Gemini API key from Google AI Studio (or Vertex AI). Signing in with a Google account
  stopped working for individuals in late 2026 ("no longer supported for Gemini Code Assist for individuals",
  pointing to Google's Antigravity); seen on 2026-11-24 with v0.71.1.

## Codex CLI (openai/codex, read at rust-v0.172.0)

Source: `codex-rs/rollout/src/recorder.rs`, `compression.rs`, `policy.rs`, `codex-rs/protocol/src/models.rs`.

- **Where:** `$CODEX_HOME/sessions/YYYY/MM/DD/rollout-<timestamp>-<conversation id>.jsonl`; `CODEX_HOME`
  defaults to `~/.codex`. A reverted thread gets `..._<rollout id>.jsonl`. Archived sessions:
  `$CODEX_HOME/archived_sessions/` (flat).
- **Compression:** a background job compresses *cold* rollouts to `.jsonl.zst`. The live session stays plain
  `.jsonl`, so glitchwall can ignore `.zst` files entirely (they are finished sessions).
- **How:** append-only JSONL, written as the session runs (the file is created on the first item). Each line is
  `{"timestamp": ..., "type": <item kind>, "payload": {...}}`; kinds include `session_meta`, `response_item`,
  `event_msg`, `turn_context`, `compacted`.
- **Tool calls** are `response_item` payloads (`type` field inside payload):
  - `function_call`: `{name, arguments, call_id, namespace?}`. `arguments` is a JSON *string* to parse.
    Shell runs here: `exec_command` with `cmd` (current; `write_stdin` feeds a still-running one), older
    `shell` with `command` as an argv list (`["bash", "-lc", "<script>"]`) and `shell_command` with a string. Also
    `update_plan`, `view_image`, MCP tools (`namespace` set), etc.
  - Output text: `exec_command` writes header lines (`Wall time: …`, `Process exited with code N`, …) then
    `Output:` and the output; the older shell wrote JSON `{"output", "metadata": {"exit_code"}}`. A nonzero exit
    code is what marks a failure (the log has no success flag). Output can also be a list of `input_text` items.
  - `function_call_output`: `{call_id, output}`, the result, matched by `call_id`.
  - `custom_tool_call` / `custom_tool_call_output`: `{name, input, call_id}` / `{call_id, output}`. `apply_patch`
    (file edits) arrives this way, `input` being the patch text (file paths are in its `*** Update File:` lines).
  - `local_shell_call`: `{call_id, status, action: {type: exec, command: [...]}}` (older shell path).
  - `web_search_call`: `{status, action}` (the query is in `action`).
- **Lifecycle:** call and output are two separate lines, matched by `call_id`. Same shape as Claude Code's
  tool_use / tool_result, so it maps onto glitchwall's cmd/out events directly.
- **Project and subagents:** `session_meta` and `turn_context` lines carry `cwd` (the project name shown);
  a subagent session has `parent_thread_id` or `source: {"subagent": ...}` in its `session_meta`.
- **Watch out:** the format changes between releases (fields added, kinds renamed). The reader must skip
  anything it doesn't know rather than fail, and the fixtures should come from a real recent session.
- **Cost to users:** ChatGPT plan (Plus and up) or an OpenAI API key.

## Plan for adding an agent

1. A reader per agent next to `logs.rs`, turning its lines into the same
   events glitchwall already draws (`cmd`, `out`, `edit`, `read`, `search`, `web`...). Redaction stays where it
   is, so every agent gets the same masking.
2. Fixtures of made-up lines in the agent's log shape (`tests/fixtures/*.json`, see `codex.rs` and `gemini.rs` for how the tests read them), with the events the reader must give for them.
3. Real-log check before release: install the agent, run a short session, compare.
4. PRIVACY.md and the README say exactly which folders are read for each agent, and each agent can be turned
   off. Only folders of agents the user turned on are read.
5. Order: Gemini CLI, Codex CLI, then OpenCode (local models).

## Not planned for now

- **Aider:** only a Markdown transcript (`.aider.chat.history.md`), no structured tool-call records.
