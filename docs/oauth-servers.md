# Grading servers behind OAuth/SSO

Some remote MCP servers only accept a token from a browser login (OAuth, often with
SSO), and mcpgrader does not run OAuth flows itself. You can still grade them through
[`mcp-remote`](https://www.npmjs.com/package/mcp-remote), which acts as a local stdio
bridge: mcpgrader starts `mcp-remote` as a command, and `mcp-remote` handles the login
and talks to the remote server. This works for any OAuth MCP server, for example
Atlassian (`https://mcp.atlassian.com/v1/mcp`), or your Linear, Notion or Sentry server
(`<linear-mcp-url>`, `<notion-mcp-url>`, `<sentry-mcp-url>`).

## Step 1: log in once

```bash
npx -y mcp-remote https://mcp.atlassian.com/v1/mcp
```

A browser opens. Log in (SSO works). `mcp-remote` caches the tokens in its own config
directory (by default `~/.mcp-auth`, or where `MCP_REMOTE_CONFIG_DIR` points). When it
reports that it is connected, press Ctrl-C. The tokens stay on your machine.

## Step 2: grade it

```bash
mcpgrader -- npx -y mcp-remote https://mcp.atlassian.com/v1/mcp
```

`mcp-remote` reuses the cached login, so no browser opens.

- **No second session.** After the main probe, mcpgrader normally runs a short raw
  JSON-RPC session in a second, fresh child process. For a command with an `mcp-remote`
  argument that is skipped automatically (a note in the report says so), because it
  would be a second proxied session that can start another login flow. `--no-raw` is
  harmless but not needed. The checks that need raw replies are skipped.
- **No warm-up.** A command with an `mcp-remote` argument is never started twice for
  timing, because its startup can open OAuth flows.
- **Startup timeout.** For an `mcp-remote` command, mcpgrader waits for the server to
  start for as long as `--timeout` (default 120 seconds) instead of 15 seconds, so a
  first-time login can finish (the last 10 seconds are kept for listing the tools). For a slow login, raise it: `--timeout 300`. If the
  start still times out, the error says the server may be waiting for a browser login.
- **What the grade covers.** The server as seen through `mcp-remote`: the tools,
  descriptions and startup time include the bridge.

## Alternative: an API token

If the provider offers API tokens, you can skip the bridge and pass the token as a
header. Atlassian, for example, accepts Basic auth with an
[API token](https://support.atlassian.com/atlassian-account/docs/manage-api-tokens-for-your-atlassian-account/):

```bash
export ATLASSIAN_BASIC=...   # base64 of "email:api-token"
mcpgrader --header 'Authorization: Basic ${ATLASSIAN_BASIC}' https://mcp.atlassian.com/v1/mcp
```

Keep the single quotes: mcpgrader expands `${ATLASSIAN_BASIC}` itself, so the secret
never lands on the command line. Header values are never printed or written to a
report. Whether a server accepts a given token type depends on the provider.

## `scan` and `batch`

`mcpgrader scan --grade` reads the MCP client configs (Claude, Cursor and others) and
grades each server it finds, including entries that run `mcp-remote`. They follow the
same rules as above: never warmed up, no raw probe, and the long startup timeout. Log
in first as in step 1, so the cached tokens are reused. `batch` works the same way for
a server whose command runs `mcp-remote`.

Timeouts are per server in `scan` and `batch`, so each `mcp-remote` entry gets its own
startup wait. In `batch`, raise it for one server with its `timeout` key (seconds, for
example `timeout = 300` in that `[[server]]` entry).
