# Local clients

Start in a trusted copy of your game. Use `ronin capabilities --json`, `ronin check --json` and `ronin inspect --json`. Generate completions with `ronin completions bash` or `ronin completions zsh`. Use `ronin schema batch` for edit operations and `ronin schema ronin_step` for a tool schema.

For MCP, start `ronin mcp --stdio --root .`, negotiate initialization, send notifications/initialized and call tools/list. Send tool arguments to tools/call and read structuredContent. Close stdin to stop. The TOML string from `ronin codex-config --json` uses absolute paths and the local working directory. Review it before installing. No global configuration changes are made.

On Unix you can instead run each command as a separate process with `ronin rpc TOOL --args file.json --json`. Use a dash for stdin. The socket starts on demand. Use `ronin rpc ping` to check the server and `ronin rpc shutdown` to finish. Append `--read-only` to mcp or rpc to block authored changes, project creation and on-disk captures.

Start with ronin_project and a fresh request_id. Include the returned project_id in subsequent requests. Use a new request_id for each action, expected_revision for changes and session_id for a world. Open it via ronin_session with action open, queue an array of frames or a scenario with ronin_input and advance with ronin_step. Use ronin_observe with the last cursor for events. Request ronin_capture explicitly for files. Use ronin_session with action close when done. Up to eight worlds remain isolated. Worlds expire after five idle minutes by default. Limits are 1800 input frames, 4 MiB per request and 64 KiB per tool response. Page queries with offset and limit. Cancellation occurs between ticks. Observe again to see completed steps.

Use ronin_forge with asset_id to inspect revisions. Submit the same edit batch to ronin_plan and ronin_apply. Inspect changed paths and re-run the original scenario. Retry a lost write with its original ID and identical arguments to recover its saved receipt. The 512 most recent world operation receipts live only in the server process. Restarting the process requires a new world.
