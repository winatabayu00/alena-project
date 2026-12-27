#!/bin/sh
# Stands in for `claude -p` in the UI test: proposes tasks only when asked for them.
case "$(cat)" in
*"Make tasks"*)
  tasks='[{"title":"Add the table","description":"Stores partners.","kind":"delegated"},{"title":"Tell the sales team","description":"d","kind":"manual"}]'
  reply='Here they are.' ;;
*)
  tasks='[]'
  reply='Who will use it?' ;;
esac
printf '{"is_error":false,"session_id":"abc","structured_output":{"reply":"%s","tasks":%s}}' "$reply" "$tasks"
