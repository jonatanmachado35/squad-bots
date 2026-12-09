#!/bin/bash
# Spike 20261208, fase 2: cria a pasta própria do spike e instala os adaptadores ACP do Claude Code e do Codex.
# Nada aqui lê credencial. Tudo fica em $SPIKE_DIR (padrão ~/.squad-bots-spike-acp); para apagar: rm -rf "$SPIKE_DIR".
set -euo pipefail
SPIKE_DIR="${SPIKE_DIR:-$HOME/.squad-bots-spike-acp}"
mkdir -p "$SPIKE_DIR"/{home,cred,work,resultados,adapters}
chmod 700 "$SPIKE_DIR" "$SPIKE_DIR/cred"
for h in claude codex opencode agy devin; do mkdir -p "$SPIKE_DIR/home/$h/tmp"; done
cd "$SPIKE_DIR/adapters"
[ -f package.json ] || npm init -y >/dev/null
npm install --ignore-scripts --no-audit --no-fund @agentclientprotocol/claude-agent-acp@0.115.1 @agentclientprotocol/codex-acp@2.13.0
echo
echo "Pronto em $SPIKE_DIR."
echo "Próximo passo: faça o login de cada harness com ./login.sh <harness>, ou escreva $SPIKE_DIR/cred/<harness>.env (veja LEIA-ME.md)."
