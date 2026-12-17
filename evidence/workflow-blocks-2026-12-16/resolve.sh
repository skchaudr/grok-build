#!/bin/zsh
# Check a definition with the PIW resolver. Starts no run. Usage: ./resolve.sh pw-scouts.workflow.ts
D=${0:A:h}
jq -nc --arg c "$D" --arg w "$D/$1" '{schema:"pi-workflows.resolve-request.v1",cwd:$c,workflowRef:$w}' |
  node ~/repos/pi-workflows/dist/server/resolver-entry.js
