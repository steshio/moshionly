# Grok Build fixtures

`tool_call.jsonl` is **recorded**, not constructed: the output of Grok Build
2.0.13 (`grok -p - --output-format streaming-messages-json
--include-partial-messages`) for one short prompt that called a local MCP
server's `echo` tool. It was recorded in an empty folder with the settings the
provider uses. Account and machine details were removed: session ids became
numbered placeholders, the working folder became `/tmp/moshionly-workdir`, and
the lists of skills and slash commands the CLI reports at the start were
emptied.

It shows the shape the stream parser relies on: the model reaches the MCP
tool through the CLI's own `search_tool` and `use_tool` steps, and the tool's
answer comes back as JSON text inside a `use_tool` result.

The failure shapes used in the tests (an error result, a turn limit, a
cancelled run, a refusal) are **constructed** from the CLI's documentation,
not recorded. Replace them with recordings when one can be made cheaply.
