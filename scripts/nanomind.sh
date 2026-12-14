#!/usr/bin/env bash
# nanomind.sh - ask the running NanoMind model one question over its Local API.
#
# Needs: curl, and the Local API switched on (NanoMind open, engine running,
# Settings > Local API). A key is needed only when one was created there; set
# NANOMIND_API_KEY to it. No build step, no Python. One request, one answer.
#
#   scripts/nanomind.sh "Explain CRDTs in two sentences"
#   echo "summarise this" | scripts/nanomind.sh
#   scripts/nanomind.sh -n 512 "..."

set -u

PORT="${NANOMIND_PORT:-11435}"
MAX_TOKENS="${NANOMIND_MAX_TOKENS:-256}"
URL="http://127.0.0.1:${PORT}"

# Empty unless the user made a key. An empty array expands to nothing, so the
# no-key case sends exactly the request it always did.
AUTH=()
if [ -n "${NANOMIND_API_KEY:-}" ]; then
  AUTH=(-H "Authorization: Bearer $NANOMIND_API_KEY")
fi

usage() {
  cat <<'USAGE'
usage: nanomind.sh [options] [prompt]
       echo "prompt" | nanomind.sh

  -n N      max tokens to generate (default 256, env NANOMIND_MAX_TOKENS)
  -p PORT   Local API port (default 11435, env NANOMIND_PORT)
  -h        this help

Set NANOMIND_API_KEY when you made an API key in Settings > Local API.

The Local API must be on: NanoMind open, engine running,
Settings > Local API switched on.

Exit codes: 0 answer printed, 1 no answer text, 2 bad use or API not answering.
USAGE
}

while getopts ":n:p:h" opt; do
  case "$opt" in
    n) MAX_TOKENS="$OPTARG" ;;
    p) PORT="$OPTARG"; URL="http://127.0.0.1:${PORT}" ;;
    h) usage; exit 0 ;;
    *) usage >&2; exit 2 ;;
  esac
done
shift $((OPTIND - 1))

case "$MAX_TOKENS" in
  '' | *[!0-9]*) echo "nanomind: -n needs a whole number, got '$MAX_TOKENS'" >&2; exit 2 ;;
esac

if [ "$#" -gt 0 ]; then
  prompt="$*"
elif [ ! -t 0 ]; then
  prompt="$(cat)"
else
  usage >&2
  exit 2
fi

if [ -z "${prompt//[[:space:]]/}" ]; then
  echo "nanomind: empty prompt" >&2
  exit 2
fi

if ! curl -sf --max-time 2 "${AUTH[@]}" "$URL/v1/models" >/dev/null; then
  cat >&2 <<EOF
nanomind: no Local API at $URL

Open NanoMind, go to Settings > Local API, switch it on, then start the
engine. The port is read when the engine starts, so restart it after the
switch.
EOF
  exit 2
fi

# JSON string body escaping: backslash, quote, CR dropped, newline as \n.
json_escape() {
  sed -e 's/\\/\\\\/g' -e 's/"/\\"/g' -e 's/\r$//' |
    awk 'BEGIN { ORS = "" } NR > 1 { printf "\\n" } { print }'
}

escaped="$(printf '%s' "$prompt" | json_escape)"

# The body goes through a file, not -d "$body". On Windows curl is a native
# program: a JSON argument is converted to the ANSI code page on the way in, so
# every non-ASCII prompt would reach the model as "?". A file keeps the UTF-8
# bytes exactly as the shell read them.
body_file="$(mktemp "${TMPDIR:-/tmp}/nanomind.XXXXXX")" || exit 2
trap 'rm -f "$body_file"' EXIT
printf '{"model":"nanomind-local","messages":[{"role":"user","content":"%s"}],"max_tokens":%s,"temperature":0,"stream":false,"chat_template_kwargs":{"enable_thinking":false}}' \
  "$escaped" "$MAX_TOKENS" > "$body_file"

# Git Bash hands a path to a native program, so Windows wants a drive letter.
body_arg="$body_file"
if command -v cygpath >/dev/null 2>&1; then
  body_arg="$(cygpath -w "$body_file")"
fi

response="$(curl -sS -X POST "$URL/v1/chat/completions" "${AUTH[@]}" \
  -H 'Content-Type: application/json' --data-binary "@$body_arg")" || exit 2

if command -v jq >/dev/null 2>&1; then
  answer="$(printf '%s' "$response" | jq -r '.choices[0].message.content // .choices[0].delta.content // empty')"
elif command -v node >/dev/null 2>&1; then
  answer="$(printf '%s' "$response" | node -e '
let s = "";
process.stdin.on("data", (d) => { s += d; });
process.stdin.on("end", () => {
  try {
    const j = JSON.parse(s);
    process.stdout.write(j.choices?.[0]?.message?.content ?? j.choices?.[0]?.delta?.content ?? "");
  } catch {
    process.stdout.write(s);
  }
});
')"
else
  printf '%s\n' "$response"
  exit 0
fi

if [ -z "$answer" ]; then
  printf 'nanomind: no reply text. Raw response:\n%s\n' "$response" >&2
  exit 1
fi

printf '%s\n' "$answer"
