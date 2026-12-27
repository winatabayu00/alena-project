#!/bin/sh
# Stands in for `claude -p` in the UI tests.
case "$*" in
*stream-json*)
  # A chat: one permission request per message, then say what the owner decided.
  while read -r message; do
    echo '{"type":"system","subtype":"init","session_id":"abc"}'
    echo '{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"touch hello.txt"}}}'
    read -r answer
    case "$answer" in
    *'"allow"'*) said='Allowed.' ;;
    *) said='Denied.' ;;
    esac
    printf '{"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"text","text":"%s"}]}}\n' "$said"
    echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'
  done
  exit ;;
esac
# A brainstorm turn: proposes tasks only when asked for them.
case "$(cat)" in
*"Make tasks"*)
  tasks='[{"title":"Add the table","description":"Stores partners.","kind":"delegated"},{"title":"Tell the sales team","description":"d","kind":"manual"}]'
  reply='Here they are.' ;;
*)
  tasks='[]'
  reply='Who will use it?' ;;
esac
printf '{"is_error":false,"session_id":"abc","structured_output":{"reply":"%s","tasks":%s}}' "$reply" "$tasks"
