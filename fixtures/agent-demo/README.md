# agent-demo

A deliberately sloppy but working MCP server for trying the mcpgrader agent skill. It is a raw JSON-RPC stdio server in Node with no dependencies (`node` 18 or newer), a small in-memory notes store with six tools:

| Tool | What is wrong with it |
|---|---|
| `add_note` | no description, undocumented parameters, no annotations |
| `get_note` | vague description ("A helper tool that does various things with notes."), undocumented parameter |
| `search_notes` | overlong description (over 1,700 characters), undocumented `limit` |
| `delete_note` | destructive, but no annotations |
| `convert_temperature` | undocumented `value`, units listed in text but not as an `enum`, no return information |
| `api_get` | thin REST proxy (`path` plus a free-form `query` object) |

Graded with mcpgrader `0.2.0-alpha.7` (release build) the starting result is **D (69)**: Quality 0, Security 97, Spec 100, Performance 100, capped at B by one QUAL001 error, with findings QUAL001, QUAL003, QUAL004, QUAL005 (4 tools), QUAL006, QUAL007, QUAL011 (6 tools), QUAL013, QUAL015 and SEC007.

## Check that it works

```bash
node --test fixtures/agent-demo/server.test.js
```

The test starts the server, calls every tool and checks the results. It also pins the tool names and parameter names, so it keeps passing after the skill improves descriptions, titles and annotations, and fails if the skill renames a tool or changes its parameters.

## Grade it

```bash
cargo build --release -p mcpgrader
target/release/mcpgrader --no-config --format json --out .mcpgrader/report.json -- node fixtures/agent-demo/server.js
```

## Try the skill on it

Work on a throwaway copy so the committed demo stays sloppy:

```bash
cp -R fixtures/agent-demo /tmp/agent-demo-work && cd /tmp/agent-demo-work
git init -q && git add -A && git commit -qm baseline   # so the agent's edits show up as a diff
export PATH="/path/to/mcpgrader/target/release:$PATH"   # the mcpgrader the skill should use
claude
```

Then ask: "Grade my MCP server (`node server.js`) with mcpgrader and fix the findings. Target grade A." Afterwards run `node --test server.test.js` in the copy, and `git diff` to see what changed. Expected: descriptions, titles and annotations improve and the tool and parameter names stay the same. `api_get` (QUAL015) should be reported and left in place, because replacing it is a design decision.
