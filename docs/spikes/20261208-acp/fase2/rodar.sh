#!/bin/bash
# Roda a fase 2 em um ou mais harnesses. Uso: ./rodar.sh claude [codex opencode agy devin]
set -euo pipefail
cd "$(dirname "$0")"
[ $# -gt 0 ] || { echo "informe ao menos um harness: claude | codex | opencode | agy | devin"; exit 2; }
for h in "$@"; do echo "=== $h"; node fase2.mjs "$h"; echo; done
