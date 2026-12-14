#!/usr/bin/env bash
# Entry point of the mcpgrader Bitbucket Pipe. It mirrors the "Run mcpgrader" step of action.yml.
# Every variable arrives as an environment variable and is only ever used quoted, never evaluated,
# and never put into a command string. Header values are secrets and are never printed.
set -euo pipefail

info() { echo "INFO: $*"; }
warn() { echo "WARNING: $*"; }
fail_usage() { echo "ERROR: $*" >&2; exit 3; }

COMMAND="${COMMAND:-}"
URL="${URL:-}"
SNAPSHOT="${SNAPSHOT:-}"
CLI="${CLI:-}"
HEADERS="${HEADERS:-}"
FAIL_UNDER="${FAIL_UNDER:-}"
LOCKED="${LOCKED:-false}"
LOCKFILE="${LOCKFILE:-}"
ARGS="${ARGS:-}"
CARD="${CARD:-}"
CARD_THEME="${CARD_THEME:-dark}"
KEEP_HOME="${KEEP_HOME:-false}"
REPORT_DIR="${REPORT_DIR:-mcpgrader-reports}"
CODE_INSIGHTS="${CODE_INSIGHTS:-true}"
COMMENT="${COMMENT:-true}"
DEBUG="${DEBUG:-false}"
token="${BITBUCKET_ACCESS_TOKEN:-}"
unset BITBUCKET_ACCESS_TOKEN

marker='<!-- mcpgrader-report -->'

# --- validate --------------------------------------------------------------------------------------

count=0
[ -n "$COMMAND" ] && count=$((count + 1))
[ -n "$URL" ] && count=$((count + 1))
[ -n "$SNAPSHOT" ] && count=$((count + 1))
[ -n "$CLI" ] && count=$((count + 1))
if [ "$count" -ne 1 ]; then
  fail_usage "Set exactly one of the variables COMMAND, URL, SNAPSHOT or CLI (got $count)."
fi
if [ -n "$CLI" ]; then
  [ -n "${CLI//[[:space:]]/}" ] || fail_usage "The CLI variable is empty."
  case "$CLI" in *$'\n'*) fail_usage "The CLI variable must be one line: the command and its fixed arguments, split on spaces." ;; esac
  if [ "$LOCKED" = true ] || [ -n "$LOCKFILE" ]; then
    fail_usage "The LOCKED and LOCKFILE variables do not apply to CLI targets."
  fi
fi
if [ -n "$HEADERS" ] && [ -z "$URL" ]; then
  fail_usage "The HEADERS variable only applies to URL targets."
fi
if [ "$KEEP_HOME" = true ] && [ -z "$CLI" ]; then
  fail_usage "The KEEP_HOME variable only applies to CLI targets."
fi
for pair in "LOCKED=$LOCKED" "KEEP_HOME=$KEEP_HOME" "CODE_INSIGHTS=$CODE_INSIGHTS" "COMMENT=$COMMENT" "DEBUG=$DEBUG"; do
  case "${pair#*=}" in
    true|false) ;;
    *) fail_usage "Variable ${pair%%=*} must be true or false." ;;
  esac
done
case "$FAIL_UNDER" in
  ""|A|B|C|D|F) ;;
  *) fail_usage "Variable FAIL_UNDER must be one of A, B, C, D or F." ;;
esac
case "$CARD_THEME" in
  dark|light) ;;
  *) fail_usage "Variable CARD_THEME must be dark or light." ;;
esac
for pair in "REPORT_DIR=$REPORT_DIR" "CARD=$CARD"; do
  case "${pair#*=}" in
    /*|[A-Za-z]:*|..|../*|*/..|*/../*) fail_usage "Variable ${pair%%=*} must be a path inside the clone directory." ;;
  esac
done
[ -n "$REPORT_DIR" ] || fail_usage "Variable REPORT_DIR must not be empty."

clone="${BITBUCKET_CLONE_DIR:-$PWD}"
cd "$clone" || fail_usage "The clone directory $clone does not exist."
clone="$(pwd)"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# --- arguments -------------------------------------------------------------------------------------

headers=()
while IFS= read -r line || [ -n "$line" ]; do
  line="${line%$'\r'}"
  [ -z "${line//[[:space:]]/}" ] && continue
  headers+=(--header "$line")
done <<< "$HEADERS"
unset HEADERS

extra=()
while IFS= read -r line || [ -n "$line" ]; do
  line="${line%$'\r'}"
  [ -z "$line" ] && continue
  extra+=("$line")
done <<< "$ARGS"

out="$clone/$REPORT_DIR"
md="$out/mcpgrader.md"
json="$out/mcpgrader.json"
junit="$clone/test-results/mcpgrader.xml"
mkdir -p "$out"
rm -f "$md" "$json"

flags=(--report "markdown=$md" --report "json=$json")
if [ -z "$CLI" ]; then
  mkdir -p "$clone/test-results"
  rm -f "$junit"
  flags+=(--report "junit=$junit")
fi
[ -n "$FAIL_UNDER" ] && flags+=(--fail-under "$FAIL_UNDER")
[ "$LOCKED" = true ] && flags+=(--locked)
[ -n "$LOCKFILE" ] && flags+=(--lockfile "$LOCKFILE")
[ "$DEBUG" = true ] && flags+=(-v)

if [ -n "$CARD" ]; then
  card="$clone/${CARD#./}"
  case "$card" in
    *'['*|*']'*|*'*'*|*'?'*) fail_usage "The CARD path must not contain [, ], * or ?." ;;
  esac
  # Read the help into a variable: a pipe into grep -q can fail under pipefail.
  help="$(mcpgrader --help 2>/dev/null || true)"
  case "$help" in
    *--card*) ;;
    *) fail_usage "The CARD variable needs mcpgrader 0.4.5 or newer. Use a newer version of the pipe." ;;
  esac
  [ -d "$card" ] && fail_usage "The CARD variable must name a PNG file, not a directory."
  mkdir -p "$(dirname "$card")"
  rm -f "$card"
  flags+=(--card "$card" --card-theme "$CARD_THEME")
fi

# cli: split on whitespace only, never through a shell. The probe runs the tool in an empty
# temporary directory, so a relative path with a slash (node ./dist/cli.js) is made absolute here.
cli=()
if [ -n "$CLI" ]; then
  if [ "$KEEP_HOME" = true ]; then
    help="$(mcpgrader cli --help 2>/dev/null || true)"
    case "$help" in
      *--keep-home*) ;;
      *) fail_usage "The KEEP_HOME variable needs mcpgrader 0.4.10 or newer. Use a newer version of the pipe." ;;
    esac
    flags+=(--keep-home)
  fi
  read -r -a words <<< "$CLI"
  for w in "${words[@]}"; do
    case "$w" in
      -*|/*) ;;
      */*) [ -e "$w" ] && w="$clone/${w#./}" ;;
    esac
    cli+=("$w")
  done
fi

# --- run -------------------------------------------------------------------------------------------

# Bash 3.2 (macOS) treats an empty array as unset under set -u, hence the ${a[@]+"${a[@]}"} form.
set +e
if [ -n "$SNAPSHOT" ]; then
  mcpgrader check --snapshot "$SNAPSHOT" "${flags[@]}" ${headers[@]+"${headers[@]}"} ${extra[@]+"${extra[@]}"}
elif [ -n "$CLI" ]; then
  mcpgrader cli "${flags[@]}" ${extra[@]+"${extra[@]}"} -- "${cli[@]}"
elif [ -n "$URL" ]; then
  mcpgrader "${flags[@]}" ${headers[@]+"${headers[@]}"} ${extra[@]+"${extra[@]}"} "$URL"
else
  mcpgrader "${flags[@]}" ${headers[@]+"${headers[@]}"} ${extra[@]+"${extra[@]}"} -- bash -c "$COMMAND"
fi
code=$?
set -e

if [ -f "$md" ]; then
  # The cli report has no marker line yet; the comment step finds its comment by it.
  if [ "$(head -n 1 "$md")" != "$marker" ]; then
    { echo "$marker"; cat "$md"; } > "$md.tmp" && mv "$md.tmp" "$md"
  fi
fi

grade=""
score=""
if [ -f "$json" ]; then
  grade="$(jq -r '.grade // empty' "$json" 2>/dev/null || true)"
  score="$(jq -r '.score // empty' "$json" 2>/dev/null || true)"
  [ -n "$grade" ] && info "mcpgrader grade $grade ($score/100). Reports are in $REPORT_DIR/."
fi

# --- http ------------------------------------------------------------------------------------------

# http METHOD URL BODY_FILE [curl args...]: the response body is left in $tmp/response.
# Succeeds on a 2xx status. Callers decide how loud a failure is.
http() {
  local method="$1" url="$2" body="$3" status
  shift 3
  local args=(-sS --max-time 30 -o "$tmp/response" -w '%{http_code}' -X "$method" -H 'Accept: application/json')
  if [ -n "$body" ]; then
    args+=(-H 'Content-Type: application/json' --data-binary "@$body")
  fi
  status="$(curl "${args[@]}" "$@" "$url")" || status=000
  HTTP_STATUS="$status"
  case "$status" in 2??) return 0 ;; *) return 1 ;; esac
}

# --- code insights ---------------------------------------------------------------------------------

code_insights() {
  local base="${MCPGRADER_PIPE_API:-http://api.bitbucket.org/2.0}"
  local proxy="${MCPGRADER_PIPE_PROXY-http://host.docker.internal:29418}"
  local report="$base/repositories/${BITBUCKET_WORKSPACE:-}/${BITBUCKET_REPO_SLUG:-}/commit/$BITBUCKET_COMMIT/reports/mcpgrader"
  local result=PASSED
  [ "$code" -ne 0 ] && result=FAILED

  jq -c --arg result "$result" '{
      title: "mcpgrader",
      details: "mcpgrader: grade \(.grade) (\(.score)/100)",
      report_type: "TEST",
      reporter: "mcpgrader",
      result: $result,
      data: ([{title: "Grade", type: "TEXT", value: .grade}, {title: "Score", type: "NUMBER", value: .score}]
        + (if .metrics.toolsListTokens.o200k_base != null
           then [{title: "tools/list tokens (o200k)", type: "NUMBER", value: .metrics.toolsListTokens.o200k_base}]
           else [] end))
    }' "$json" > "$tmp/insights.json" || return 1
  http PUT "$report" "$tmp/insights.json" --proxy "$proxy" || { echo "report request failed with HTTP $HTTP_STATUS" >&2; return 1; }

  jq -c '[(.findings // []) | to_entries[] | .key as $i | .value as $f
      | {rank: (if $f.severity == "error" then 0 elif $f.severity == "warn" then 1 else 2 end),
         a: ({external_id: "\($f.id)-\($i)",
              annotation_type: (if $f.category == "security" then "VULNERABILITY" else "CODE_SMELL" end),
              summary: (($f.message // $f.id) | .[:450]),
              severity: (if $f.severity == "error" then "HIGH" elif $f.severity == "warn" then "MEDIUM" else "LOW" end)}
             + (if $f.fix then {details: ($f.fix | .[:2000])} else {} end))}]
      | sort_by(.rank) | .[:100] | map(.a)' "$json" > "$tmp/annotations.json" || return 1
  if [ "$(jq 'length' "$tmp/annotations.json")" -gt 0 ]; then
    http POST "$report/annotations" "$tmp/annotations.json" --proxy "$proxy" || { echo "annotations request failed with HTTP $HTTP_STATUS" >&2; return 1; }
  fi
}

if [ "$CODE_INSIGHTS" = true ] && [ -f "$json" ]; then
  if [ -z "${BITBUCKET_COMMIT:-}" ]; then
    info "BITBUCKET_COMMIT is not set, so no Code Insights report is sent."
  elif ! code_insights; then
    warn "Could not send the Code Insights report. The pipe result is not affected."
  fi
fi

# --- pull request comment --------------------------------------------------------------------------

post_comment() {
  local base="${MCPGRADER_PIPE_API:-https://api.bitbucket.org/2.0}"
  local comments="$base/repositories/${BITBUCKET_WORKSPACE:-}/${BITBUCKET_REPO_SLUG:-}/pullrequests/$BITBUCKET_PR_ID/comments"
  local auth="$tmp/auth" url id=""
  ( umask 077; printf 'Authorization: Bearer %s\n' "$token" > "$auth" )

  url="$comments?pagelen=100"
  while [ -n "$url" ]; do
    http GET "$url" "" -H "@$auth" || { echo "listing comments failed with HTTP $HTTP_STATUS" >&2; return 1; }
    id="$(jq -r --arg m "$marker" '[.values[]? | select((.deleted | not) and ((.content.raw // "") | startswith($m)))][0].id // empty' "$tmp/response")" || return 1
    [ -n "$id" ] && break
    url="$(jq -r '.next // empty' "$tmp/response")" || return 1
    # The token only ever goes to the API it was meant for.
    case "$url" in "" | "$base"/*) ;; *) echo "ignoring a next link outside $base" >&2; url="" ;; esac
  done

  jq -n --rawfile raw "$md" '{content: {raw: $raw}}' > "$tmp/comment.json" || return 1
  if [ -n "$id" ]; then
    # A marker comment the token may not edit (someone else's) gets a new comment instead.
    http PUT "$comments/$id" "$tmp/comment.json" -H "@$auth" && return 0
    echo "updating comment $id failed with HTTP $HTTP_STATUS; posting a new one" >&2
    http POST "$comments" "$tmp/comment.json" -H "@$auth" || { echo "posting the comment failed with HTTP $HTTP_STATUS" >&2; return 1; }
  else
    http POST "$comments" "$tmp/comment.json" -H "@$auth" || { echo "posting the comment failed with HTTP $HTTP_STATUS" >&2; return 1; }
  fi
}

if [ "$COMMENT" = true ] && [ -z "${BITBUCKET_PR_ID:-}" ]; then
  info "No pull request comment: this is not a pull request pipeline (BITBUCKET_PR_ID is not set)."
elif [ "$COMMENT" = true ]; then
  if [ -z "$token" ]; then
    info "No pull request comment: BITBUCKET_ACCESS_TOKEN is not set. Add a repository access token with the pullrequest:write scope as a secured repository variable named BITBUCKET_ACCESS_TOKEN, or set COMMENT to false to hide this notice."
  elif [ -f "$md" ]; then
    if ! post_comment; then
      warn "Could not post the mcpgrader comment. The token needs the pullrequest:write scope. The pipe result is not affected."
    fi
  fi
fi

# --- exit ------------------------------------------------------------------------------------------

case "$code" in
  0) ;;
  1) echo "ERROR: mcpgrader grade is below FAIL_UNDER." >&2 ;;
  2) echo "ERROR: mcpgrader could not probe the server." >&2 ;;
  *) echo "ERROR: mcpgrader exited with code $code." >&2 ;;
esac
exit "$code"
