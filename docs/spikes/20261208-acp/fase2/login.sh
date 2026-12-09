#!/bin/bash
# Abre o login oficial do harness com HOME próprio do spike e ambiente limpo (env -i):
# nada do seu shell, do seu HOME ou das suas variáveis entra. O login fica só em $SPIKE_DIR/home/<harness>.
# Uso: ./login.sh claude | codex | opencode | agy | devin
set -euo pipefail
SPIKE_DIR="${SPIKE_DIR:-$HOME/.squad-bots-spike-acp}"
h="${1:?informe o harness: claude | codex | opencode | agy | devin}"
H="$SPIKE_DIR/home/$h"; mkdir -p "$H/tmp"
NODE_DIR="$(dirname "$(command -v node)")"
A="$SPIKE_DIR/adapters/node_modules"
case "$h" in
  claude)   CMD=("$A/@anthropic-ai/claude-agent-sdk-darwin-arm64/claude" auth login) ;;
  codex)    CMD=("$A/.bin/codex" login) ;;
  # --standalone: servidor privado. Sem ele, o OpenCode tenta subir o serviço de fundo numa porta fixa,
  # que pode estar ocupada por outro programa (aqui estava, pelo Docker) e o login falha.
  opencode) CMD=("$HOME/.opencode/bin/opencode" auth login --standalone) ;;
  agy)      CMD=("$HOME/.gemini/bin/agy") ;;
  devin)    CMD=("/Applications/Devin.app/Contents/Resources/app/extensions/windsurf/devin/bin/devin" auth login) ;;
  *) echo "harness desconhecido: $h"; exit 2 ;;
esac
[ -x "${CMD[0]}" ] || { echo "binário não encontrado: ${CMD[0]} (rodou preparar.sh?)"; exit 2; }
[ "$h" = agy ] && echo "O agy abre a tela dele: faça o login e saia com /exit (ou Ctrl+C) depois de logado."
# Claude Code no macOS guarda o login no Keychain, que só funciona com o HOME real. O isolamento vem do
# CLAUDE_CONFIG_DIR próprio: com ele, o Claude Code usa outra entrada do Keychain e não enxerga o seu login.
EXTRA=(); HOME_PROC="$H"
if [ "$h" = claude ]; then mkdir -p "$H/cfg"; HOME_PROC="$HOME"; EXTRA=(CLAUDE_CONFIG_DIR="$H/cfg"); fi
exec env -i HOME="$HOME_PROC" ${EXTRA[@]+"${EXTRA[@]}"} TMPDIR="$H/tmp" PATH="/usr/bin:/bin:/usr/sbin:/sbin:$NODE_DIR" TERM="${TERM:-xterm-256color}" LANG=en_US.UTF-8 "${CMD[@]}"
