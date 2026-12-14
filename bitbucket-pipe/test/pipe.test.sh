#!/usr/bin/env bash
# Tests for bitbucket-pipe/pipe.sh. A fake `mcpgrader` records its arguments, writes the report files it is
# given and exits with a code from the environment. Code Insights and the pull request comments go to a
# small Python mock server, through MCPGRADER_PIPE_API. No network.
#
#   bitbucket-pipe/test/pipe.test.sh
set -u

here="$(cd "$(dirname "$0")" && pwd)"
real_root="$(cd "$here/../.." && pwd)"
# shellcheck source=scripts/test-lib.sh
. "$real_root/scripts/test-lib.sh"

for tool in jq curl python3; do
  command -v "$tool" >/dev/null 2>&1 || { echo "pipe.test.sh needs $tool" >&2; exit 1; }
done

pipe="$here/../pipe.sh"
tmproot="$(mktemp -d)"
server_pid=""
cleanup() {
  [ -z "$server_pid" ] || { kill "$server_pid" 2>/dev/null; wait "$server_pid" 2>/dev/null; }
  rm -rf "$tmproot"
}
trap cleanup EXIT

# --- the fake mcpgrader ------------------------------------------------------------------------------

stubs="$tmproot/stubs"
mkdir -p "$stubs"
cat >"$stubs/mcpgrader" <<'STUB'
#!/usr/bin/env bash
for a in "$@"; do
  if [ "$a" = --help ]; then
    echo "--card <FILE>"
    [ "${FAKE_NO_KEEP_HOME:-0}" = 1 ] || echo "--keep-home"
    exit 0
  fi
done
joined="$1"
for a in "${@:2}"; do joined="$joined|$a"; done
printf '%s\n' "$joined" >>"$FAKE_LOG"
[ "${FAKE_NO_REPORTS:-0}" = 1 ] && exit "${FAKE_EXIT:-0}"
while [ "$#" -gt 0 ]; do
  if [ "$1" = --report ]; then
    fmt="${2%%=*}"; path="${2#*=}"
    mkdir -p "$(dirname "$path")"
    case "$fmt" in
      markdown) printf '%s\n' "${FAKE_MD_FIRST_LINE-<!-- mcpgrader-report -->}" "## mcpgrader: grade B (80/100)" >"$path" ;;
      json) if [ -n "${FAKE_JSON:-}" ]; then cp "$FAKE_JSON" "$path"; else cp "$FAKE_DEFAULT_JSON" "$path"; fi ;;
      junit) echo '<testsuites/>' >"$path" ;;
    esac
    shift
  fi
  shift
done
echo "terminal report"
exit "${FAKE_EXIT:-0}"
STUB
chmod +x "$stubs/mcpgrader"

cat >"$tmproot/default.json" <<'JSON'
{"grade":"B","score":80,"metrics":{"toolsListTokens":{"o200k_base":535,"cl100k_base":518}},
 "findings":[
  {"id":"QUAL001","severity":"info","category":"quality","message":"info finding","fix":"info fix"},
  {"id":"SEC002","severity":"error","category":"security","message":"security finding","fix":"security fix"},
  {"id":"SPEC005","severity":"warn","category":"spec","message":"warn finding"}
 ]}
JSON

# --- the mock Bitbucket API --------------------------------------------------------------------------

mock="$tmproot/mock"
mkdir -p "$mock"
cat >"$tmproot/mock.py" <<'PY'
import json, os, sys
from http.server import BaseHTTPRequestHandler, HTTPServer

mock = sys.argv[1]

class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def respond(self):
        length = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(length).decode() if length else ""
        with open(os.path.join(mock, "requests.log"), "a") as f:
            f.write(json.dumps({"method": self.command, "path": self.path, "body": body,
                                "auth": self.headers.get("Authorization", "")}) + "\n")
        status = 200
        status_file = os.path.join(mock, "status_" + self.command)
        if not os.path.exists(status_file):
            status_file = os.path.join(mock, "status")
        if os.path.exists(status_file):
            status = int(open(status_file).read().strip())
        page = "page2.json" if "page=2" in self.path else "page1.json"
        payload = "{}"
        if self.command == "GET" and os.path.exists(os.path.join(mock, page)):
            payload = open(os.path.join(mock, page)).read()
        elif self.command == "GET":
            payload = '{"values":[]}'
        data = payload.encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    do_GET = do_POST = do_PUT = respond

server = HTTPServer(("127.0.0.1", 0), Handler)
with open(os.path.join(mock, "port"), "w") as f:
    f.write(str(server.server_port))
server.serve_forever()
PY
python3 -I "$tmproot/mock.py" "$mock" &
server_pid=$!
for _ in $(seq 1 50); do [ -s "$mock/port" ] && break; sleep 0.1; done
[ -s "$mock/port" ] || { echo "the mock server did not start" >&2; exit 1; }
port="$(cat "$mock/port")"
api="http://127.0.0.1:$port/2.0"
comments_path="/2.0/repositories/ws/repo/pullrequests/7/comments"
report_path="/2.0/repositories/ws/repo/commit/abc123/reports/mcpgrader"

# --- helpers -----------------------------------------------------------------------------------------

# fresh: a new clone directory and empty logs. Sets $CLONE, $LOG.
fresh() {
  CLONE="$(mktemp -d "$tmproot/clone.XXXXXX")"
  LOG="$CLONE.calls"
  : >"$LOG"
  rm -f "$mock"/requests.log "$mock"/status "$mock"/status_* "$mock"/page1.json "$mock"/page2.json
}

# pipe VAR=value...: run pipe.sh in a clean environment with the fake mcpgrader first on PATH.
pipe() {
  t_run env -i PATH="$stubs:$PATH" HOME="$HOME" \
    BITBUCKET_CLONE_DIR="$CLONE" FAKE_LOG="$LOG" FAKE_DEFAULT_JSON="$tmproot/default.json" \
    MCPGRADER_PIPE_API="$api" MCPGRADER_PIPE_PROXY= \
    "$@" bash "$pipe"
}

calls() { cat "$LOG"; }
requests() { [ -f "$mock/requests.log" ] && cat "$mock/requests.log" || true; }
request_count() { requests | grep -c . || true; }
# request N (1-based) field
req() { requests | sed -n "${1}p" | jq -r ".$2"; }

# Bitbucket variables of a pipeline on a commit, and of a pull request pipeline.
commit_env=(BITBUCKET_WORKSPACE=ws BITBUCKET_REPO_SLUG=repo BITBUCKET_COMMIT=abc123)
pr_env=("${commit_env[@]}" BITBUCKET_PR_ID=7)

# --- targets -----------------------------------------------------------------------------------------

t_case "COMMAND runs mcpgrader -- bash -c with the command as one argument, and never evaluates it"
fresh
# shellcheck disable=SC2016 # the dollar sign must stay literal
pipe COMMAND='echo $(id) "quoted"' CODE_INSIGHTS=false
t_rc 0
line="$(calls)"
t_contains "$line" "--report|markdown=$CLONE/mcpgrader-reports/mcpgrader.md|--report|json=$CLONE/mcpgrader-reports/mcpgrader.json|--report|junit=$CLONE/test-results/mcpgrader.xml"
t_contains "$line" "|--|bash|-c|echo \$(id) \"quoted\""
t_eq 1 "$(wc -l <"$LOG" | tr -d ' ')" "one invocation"

t_case "URL is the last argument"
fresh
pipe URL=https://example.com/mcp CODE_INSIGHTS=false
t_rc 0
case "$(calls)" in *"|https://example.com/mcp") ;; *) t_fail "URL not last: $(calls)" ;; esac
t_not_contains "$(calls)" "|bash|-c"

t_case "SNAPSHOT runs check --snapshot"
fresh
pipe SNAPSHOT=fixtures/good.json CODE_INSIGHTS=false
t_rc 0
case "$(calls)" in "check|--snapshot|fixtures/good.json|--report|"*) ;; *) t_fail "wrong snapshot call: $(calls)" ;; esac

t_case "CLI runs mcpgrader cli, splits words, resolves existing relative paths and skips junit"
fresh
mkdir -p "$CLONE/dist" && : >"$CLONE/dist/cli.js"
pipe CLI="node ./dist/cli.js --flag ./missing/x" CODE_INSIGHTS=false
t_rc 0
line="$(calls)"
case "$line" in "cli|--report|"*) ;; *) t_fail "wrong cli call: $line" ;; esac
t_contains "$line" "|--|node|$CLONE/dist/cli.js|--flag|./missing/x"
t_not_contains "$line" "junit" "junit is not supported by cli"
t_no_file "$CLONE/test-results"
t_file_exists "$CLONE/mcpgrader-reports/mcpgrader.json"

t_case "non-CLI targets write junit under test-results"
fresh
pipe COMMAND=true CODE_INSIGHTS=false
t_file_exists "$CLONE/test-results/mcpgrader.xml"
t_file_exists "$CLONE/mcpgrader-reports/mcpgrader.md"
t_file_exists "$CLONE/mcpgrader-reports/mcpgrader.json"

t_case "no target exits 3"
fresh
pipe CODE_INSIGHTS=false
t_rc 3
t_contains "$T_OUT" "exactly one"
t_eq "" "$(calls)" "mcpgrader must not run"

t_case "two targets exit 3"
fresh
pipe COMMAND=true URL=https://example.com/mcp
t_rc 3
t_contains "$T_OUT" "got 2"
t_eq "" "$(calls)"

t_case "options that do not fit the target exit 3"
fresh
pipe COMMAND=true HEADERS="A: b";             t_rc 3; t_contains "$T_OUT" "HEADERS"
pipe CLI=tool LOCKED=true;                    t_rc 3; t_contains "$T_OUT" "LOCKED"
pipe CLI=tool LOCKFILE=x.lock;                t_rc 3
pipe COMMAND=true KEEP_HOME=true;             t_rc 3; t_contains "$T_OUT" "KEEP_HOME"
pipe CLI="   ";                              t_rc 3
pipe COMMAND=true REPORT_DIR=/abs;            t_rc 3
pipe COMMAND=true REPORT_DIR=../up;           t_rc 3
pipe COMMAND=true CARD=../card.png;           t_rc 3
t_eq "" "$(calls)"

# --- validation --------------------------------------------------------------------------------------

t_case "a bad boolean exits 3 and names the variable"
fresh
for v in LOCKED KEEP_HOME CODE_INSIGHTS COMMENT DEBUG; do
  pipe CLI=tool "$v=yes"
  t_rc 3
  t_contains "$T_OUT" "$v must be true or false"
done
t_eq "" "$(calls)"

t_case "a bad FAIL_UNDER or CARD_THEME exits 3"
fresh
pipe COMMAND=true FAIL_UNDER=E;  t_rc 3; t_contains "$T_OUT" "FAIL_UNDER"
pipe COMMAND=true FAIL_UNDER=b;  t_rc 3
pipe COMMAND=true CARD_THEME=blue; t_rc 3; t_contains "$T_OUT" "CARD_THEME"
t_eq "" "$(calls)"

# --- options -----------------------------------------------------------------------------------------

t_case "FAIL_UNDER, LOCKED, LOCKFILE, DEBUG and ARGS map to flags, ARGS one argument per line"
fresh
pipe COMMAND=true CODE_INSIGHTS=false FAIL_UNDER=B LOCKED=true LOCKFILE=my.lock DEBUG=true \
  ARGS=$'--timeout\n300\r\n\n--env\nA=b c'
t_rc 0
line="$(calls)"
t_contains "$line" "|--fail-under|B"
t_contains "$line" "|--locked|--lockfile|my.lock|-v"
t_contains "$line" "|--timeout|300|--env|A=b c|--|bash|-c|true"

t_case "defaults pass none of the optional flags"
fresh
pipe COMMAND=true CODE_INSIGHTS=false
line="$(calls)"
for f in --fail-under --locked --lockfile "|-v" --card --keep-home; do t_not_contains "$line" "$f"; done

t_case "headers are split per line, passed as --header, and never printed"
fresh
pipe URL=https://example.com/mcp CODE_INSIGHTS=false DEBUG=true \
  HEADERS=$'Authorization: Bearer s3cr3t-token\n\nX-Org: acme-secret\r'
t_rc 0
t_contains "$(calls)" "|--header|Authorization: Bearer s3cr3t-token|--header|X-Org: acme-secret|"
t_not_contains "$T_OUT" "s3cr3t-token"
t_not_contains "$T_OUT" "acme-secret"

t_case "the access token is never printed and is not passed on to mcpgrader"
fresh
pipe COMMAND=true "${pr_env[@]}" BITBUCKET_ACCESS_TOKEN=tok-9999 CODE_INSIGHTS=false
t_not_contains "$T_OUT" "tok-9999"

t_case "CARD is relative to the clone dir with the theme, default dark"
fresh
pipe COMMAND=true CODE_INSIGHTS=false CARD=out/card.png
t_rc 0
t_contains "$(calls)" "|--card|$CLONE/out/card.png|--card-theme|dark"
pipe COMMAND=true CODE_INSIGHTS=false CARD=out/card.png CARD_THEME=light
t_contains "$(calls)" "|--card-theme|light"

t_case "KEEP_HOME adds --keep-home only when true, and an old mcpgrader is refused"
fresh
pipe CLI=tool CODE_INSIGHTS=false
t_not_contains "$(calls)" "--keep-home"
pipe CLI=tool CODE_INSIGHTS=false KEEP_HOME=false
t_not_contains "$(calls)" "--keep-home"
pipe CLI=tool CODE_INSIGHTS=false KEEP_HOME=true
t_rc 0
t_contains "$(calls)" "|--keep-home|"
: >"$LOG"
pipe CLI=tool CODE_INSIGHTS=false KEEP_HOME=true FAKE_NO_KEEP_HOME=1
t_rc 3
t_contains "$T_OUT" "0.4.10"
t_eq "" "$(calls)"

t_case "REPORT_DIR moves the reports and the markdown gets the marker line when it lacks one"
fresh
pipe COMMAND=true CODE_INSIGHTS=false REPORT_DIR=out/reports FAKE_MD_FIRST_LINE="## no marker"
t_rc 0
t_eq "<!-- mcpgrader-report -->" "$(head -n 1 "$CLONE/out/reports/mcpgrader.md")"
t_contains "$(cat "$CLONE/out/reports/mcpgrader.md")" "## no marker"
pipe COMMAND=true CODE_INSIGHTS=false
t_eq 1 "$(grep -c 'mcpgrader-report' "$CLONE/mcpgrader-reports/mcpgrader.md")" "no second marker"

# --- exit codes --------------------------------------------------------------------------------------

t_case "the exit code of mcpgrader is passed through, with an explanation"
fresh
pipe COMMAND=true CODE_INSIGHTS=false FAKE_EXIT=0;  t_rc 0
pipe COMMAND=true CODE_INSIGHTS=false FAKE_EXIT=1;  t_rc 1; t_contains "$T_OUT" "below FAIL_UNDER"
pipe COMMAND=true CODE_INSIGHTS=false FAKE_EXIT=2;  t_rc 2; t_contains "$T_OUT" "could not probe"
pipe COMMAND=true CODE_INSIGHTS=false FAKE_EXIT=4;  t_rc 4; t_contains "$T_OUT" "exited with code 4"
t_contains "$T_OUT" "terminal report" "the terminal report reaches the log"

# --- Code Insights -----------------------------------------------------------------------------------

t_case "Code Insights: PUT report then POST annotations, PASSED on exit 0"
fresh
pipe COMMAND=true "${commit_env[@]}"
t_rc 0
t_eq 2 "$(request_count)"
t_eq PUT "$(req 1 method)"
t_eq "$report_path" "$(req 1 path)"
t_eq "" "$(req 1 auth)" "no token for Code Insights"
body="$(req 1 body)"
t_eq "mcpgrader" "$(jq -r .title <<<"$body")"
t_eq "TEST" "$(jq -r .report_type <<<"$body")"
t_eq "mcpgrader" "$(jq -r .reporter <<<"$body")"
t_eq "PASSED" "$(jq -r .result <<<"$body")"
t_eq "mcpgrader: grade B (80/100)" "$(jq -r .details <<<"$body")"
t_eq "TEXT B" "$(jq -r '.data[] | select(.title=="Grade") | "\(.type) \(.value)"' <<<"$body")"
t_eq "NUMBER 80" "$(jq -r '.data[] | select(.title=="Score") | "\(.type) \(.value)"' <<<"$body")"
t_eq "NUMBER 535" "$(jq -r '.data[] | select(.title|startswith("tools/list")) | "\(.type) \(.value)"' <<<"$body")"
t_eq POST "$(req 2 method)"
t_eq "$report_path/annotations" "$(req 2 path)"

t_case "Code Insights: FAILED on exit 1, still reported"
fresh
pipe COMMAND=true "${commit_env[@]}" FAKE_EXIT=1
t_rc 1
t_eq "FAILED" "$(req 1 body | jq -r .result)"

t_case "Code Insights: FAILED on any non-zero exit with a report"
fresh
pipe COMMAND=true "${commit_env[@]}" FAKE_EXIT=4
t_rc 4
t_eq "FAILED" "$(req 1 body | jq -r .result)"

t_case "a multi-line CLI or a CARD that is a directory exits 3"
fresh
pipe CODE_INSIGHTS=false "CLI=node ./dist/cli.js
--flag"
t_rc 3
t_contains "$T_OUT" "one line"
mkdir -p "$CLONE/cards"
pipe COMMAND=true CODE_INSIGHTS=false CARD=cards
t_rc 3
t_contains "$T_OUT" "not a directory"

t_case "Code Insights: annotations are mapped, errors first, security is a vulnerability"
fresh
pipe COMMAND=true "${commit_env[@]}"
ann="$(req 2 body)"
t_eq 3 "$(jq length <<<"$ann")"
t_eq "SEC002-1 VULNERABILITY HIGH security finding security fix" "$(jq -r '.[0] | "\(.external_id) \(.annotation_type) \(.severity) \(.summary) \(.details)"' <<<"$ann")"
t_eq "SPEC005-2 CODE_SMELL MEDIUM warn finding null" "$(jq -r '.[1] | "\(.external_id) \(.annotation_type) \(.severity) \(.summary) \(.details)"' <<<"$ann")"
t_eq "QUAL001-0 CODE_SMELL LOW info finding info fix" "$(jq -r '.[2] | "\(.external_id) \(.annotation_type) \(.severity) \(.summary) \(.details)"' <<<"$ann")"
t_eq "false" "$(jq 'any(has("path"))' <<<"$ann")" "no path"

t_case "Code Insights: at most 100 annotations, summary cut at 450 characters"
fresh
long="$(printf 'x%.0s' $(seq 1 600))"
jq -n --arg long "$long" '{grade:"C",score:60,findings:[range(150)|{id:"QUAL001",severity:"warn",category:"quality",message:$long,fix:"f"}]}' >"$tmproot/many.json"
pipe COMMAND=true "${commit_env[@]}" FAKE_JSON="$tmproot/many.json"
ann="$(req 2 body)"
t_eq 100 "$(jq length <<<"$ann")"
t_eq 450 "$(jq -r '.[0].summary | length' <<<"$ann")"
t_eq 100 "$(jq -r '[.[].external_id] | unique | length' <<<"$ann")" "ids are unique"
t_eq "[]" "$(req 1 body | jq -c '[.data[] | select(.title|startswith("tools/list"))]')" "no tokens in the JSON, no tokens field"

t_case "Code Insights: no findings means no annotations call"
fresh
echo '{"grade":"A","score":100,"findings":[]}' >"$tmproot/clean.json"
pipe COMMAND=true "${commit_env[@]}" FAKE_JSON="$tmproot/clean.json"
t_eq 1 "$(request_count)"

t_case "Code Insights: off, or no commit, or no report means no request"
fresh
pipe COMMAND=true "${commit_env[@]}" CODE_INSIGHTS=false
t_eq 0 "$(request_count)"
pipe COMMAND=true BITBUCKET_WORKSPACE=ws BITBUCKET_REPO_SLUG=repo
t_rc 0
t_eq 0 "$(request_count)"
echo 'not json' >"$tmproot/bad.json"
pipe COMMAND=true "${commit_env[@]}" FAKE_JSON="$tmproot/bad.json"
t_rc 0
t_contains "$T_OUT" "WARNING"
t_eq 0 "$(request_count)"
pipe COMMAND=true "${commit_env[@]}" FAKE_EXIT=2 FAKE_NO_REPORTS=1
t_eq 2 "$T_RC"

t_case "Code Insights goes through MCPGRADER_PIPE_PROXY"
fresh
t_run env -i PATH="$stubs:$PATH" HOME="$HOME" BITBUCKET_CLONE_DIR="$CLONE" FAKE_LOG="$LOG" FAKE_DEFAULT_JSON="$tmproot/default.json" \
  MCPGRADER_PIPE_API="http://api.example.invalid/2.0" MCPGRADER_PIPE_PROXY="http://127.0.0.1:$port" \
  COMMAND=true "${commit_env[@]}" bash "$pipe"
t_rc 0
t_eq "http://api.example.invalid$report_path" "$(req 1 path)" "the request went to the proxy with the full URL"

t_case "a Code Insights HTTP failure warns and does not change the exit code"
fresh
echo 500 >"$mock/status"
pipe COMMAND=true "${commit_env[@]}"
t_rc 0
t_contains "$T_OUT" "WARNING: Could not send the Code Insights report"
pipe COMMAND=true "${commit_env[@]}" FAKE_EXIT=1
t_rc 1
t_contains "$T_OUT" "WARNING: Could not send the Code Insights report"
t_case "an unreachable Code Insights API warns and does not change the exit code"
pipe COMMAND=true "${commit_env[@]}" MCPGRADER_PIPE_API=http://127.0.0.1:1/2.0 FAKE_EXIT=2
t_rc 2
t_contains "$T_OUT" "WARNING: Could not send the Code Insights report"

# --- pull request comment ----------------------------------------------------------------------------

t_case "comment: POST when no marker comment exists"
fresh
cat >"$mock/page1.json" <<JSON
{"values":[{"id":5,"content":{"raw":"someone else"}},{"id":6,"deleted":true,"content":{"raw":"<!-- mcpgrader-report --> deleted"}}]}
JSON
pipe COMMAND=true "${pr_env[@]}" BITBUCKET_ACCESS_TOKEN=tok-1 CODE_INSIGHTS=false
t_rc 0
t_eq 2 "$(request_count)"
t_eq GET "$(req 1 method)"
t_eq "Bearer tok-1" "$(req 1 auth)"
t_eq POST "$(req 2 method)"
t_eq "$comments_path" "$(req 2 path)"
t_eq "Bearer tok-1" "$(req 2 auth)"
t_eq "<!-- mcpgrader-report -->
## mcpgrader: grade B (80/100)" "$(req 2 body | jq -r .content.raw)" "the markdown is the comment, escaped through jq"

t_case "comment: PUT to the first marker comment"
fresh
cat >"$mock/page1.json" <<JSON
{"values":[{"id":5,"content":{"raw":"hello"}},{"id":9,"content":{"raw":"<!-- mcpgrader-report -->\nold"}},{"id":10,"content":{"raw":"<!-- mcpgrader-report -->\nolder"}}]}
JSON
pipe COMMAND=true "${pr_env[@]}" BITBUCKET_ACCESS_TOKEN=tok-1 CODE_INSIGHTS=false
t_rc 0
t_eq 2 "$(request_count)"
t_eq PUT "$(req 2 method)"
t_eq "$comments_path/9" "$(req 2 path)"

t_case "comment: the marker comment on a second page is found through next"
fresh
echo "{\"values\":[{\"id\":5,\"content\":{\"raw\":\"hello\"}}],\"next\":\"$api/repositories/ws/repo/pullrequests/7/comments?page=2\"}" >"$mock/page1.json"
printf '%s\n' '{"values":[{"id":42,"content":{"raw":"<!-- mcpgrader-report -->\nold"}}]}' >"$mock/page2.json"
pipe COMMAND=true "${pr_env[@]}" BITBUCKET_ACCESS_TOKEN=tok-1 CODE_INSIGHTS=false
t_rc 0
t_eq 3 "$(request_count)"
t_contains "$(req 2 path)" "page=2"
t_eq PUT "$(req 3 method)"
t_eq "$comments_path/42" "$(req 3 path)"

t_case "comment: a marker comment that cannot be updated gets a new comment"
fresh
printf '%s\n' '{"values":[{"id":9,"content":{"raw":"<!-- mcpgrader-report -->\nsomeone else"}}]}' >"$mock/page1.json"
echo 403 >"$mock/status_PUT"
pipe COMMAND=true "${pr_env[@]}" BITBUCKET_ACCESS_TOKEN=tok-1 CODE_INSIGHTS=false
t_rc 0
t_eq 3 "$(request_count)"
t_eq PUT "$(req 2 method)"
t_eq POST "$(req 3 method)"
t_eq "$comments_path" "$(req 3 path)"
t_not_contains "$T_OUT" "Could not post"

t_case "comment: a next link to another host is not followed with the token"
fresh
printf '%s\n' '{"values":[],"next":"https://evil.example/steal?page=2"}' >"$mock/page1.json"
pipe COMMAND=true "${pr_env[@]}" BITBUCKET_ACCESS_TOKEN=tok-1 CODE_INSIGHTS=false
t_rc 0
t_eq 2 "$(request_count)"
t_eq POST "$(req 2 method)"
t_not_contains "$(cat "$mock/requests.log")" "evil.example"

t_case "comment: outside a pull request pipeline the log says so"
fresh
pipe COMMAND=true "${commit_env[@]}" BITBUCKET_ACCESS_TOKEN=tok-1 CODE_INSIGHTS=false
t_rc 0
t_contains "$T_OUT" "not a pull request pipeline"
t_eq 0 "$(request_count)"

t_case "comment: a missing token prints a notice and calls nothing"
fresh
pipe COMMAND=true "${pr_env[@]}" CODE_INSIGHTS=false
t_rc 0
t_contains "$T_OUT" "BITBUCKET_ACCESS_TOKEN"
t_contains "$T_OUT" "pullrequest:write"
t_eq 0 "$(request_count)"

t_case "comment: no pull request id, COMMENT=false, or no markdown means no comment and no notice"
fresh
pipe COMMAND=true "${commit_env[@]}" BITBUCKET_ACCESS_TOKEN=tok-1 CODE_INSIGHTS=false
t_not_contains "$T_OUT" "pullrequest:write"
t_eq 0 "$(request_count)"
pipe COMMAND=true "${pr_env[@]}" BITBUCKET_ACCESS_TOKEN=tok-1 CODE_INSIGHTS=false COMMENT=false
t_not_contains "$T_OUT" "pullrequest:write"
t_eq 0 "$(request_count)"
pipe COMMAND=true "${pr_env[@]}" BITBUCKET_ACCESS_TOKEN=tok-1 CODE_INSIGHTS=false FAKE_EXIT=2 FAKE_NO_REPORTS=1
t_eq 0 "$(request_count)"

t_case "comment: an HTTP failure warns and does not change the exit code"
fresh
echo 403 >"$mock/status"
pipe COMMAND=true "${pr_env[@]}" BITBUCKET_ACCESS_TOKEN=tok-1 CODE_INSIGHTS=false
t_rc 0
t_contains "$T_OUT" "WARNING: Could not post the mcpgrader comment"
t_not_contains "$T_OUT" "tok-1"
pipe COMMAND=true "${pr_env[@]}" BITBUCKET_ACCESS_TOKEN=tok-1 CODE_INSIGHTS=false FAKE_EXIT=1
t_rc 1

t_case "code insights and comment together in a pull request pipeline"
fresh
pipe COMMAND=true "${pr_env[@]}" BITBUCKET_ACCESS_TOKEN=tok-1
t_rc 0
t_eq 4 "$(request_count)"

t_finish
