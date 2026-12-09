#!/bin/bash
# Gera os perfis do Seatbelt do S-PUSH em $SAIDA (padrão: ~/.squad-bots-spike-push/perfis).
# proxy.sb      : rede só para o proxy local (localhost:$PORTA_PROXY), mais loopback extra opcional ($LOOPBACK_EXTRA, ex.: "*" para medir o OpenCode)
# aberto443.sb  : perfil atual dos modos login oficial e endereço remoto (443 para qualquer host, mais resolução de nomes)
# Os dois negam leitura e escrita nas pastas pessoais sensíveis e escrita em configuração e ganchos de $REPO_GIT (se definido).
set -euo pipefail
SAIDA="${SAIDA:-$HOME/.squad-bots-spike-push/perfis}"; mkdir -p "$SAIDA"
PORTA_PROXY="${PORTA_PROXY:-18443}"
R="$HOME"
pessoais="(subpath \"$R/.ssh\") (subpath \"$R/.aws\") (subpath \"$R/.config/gh\") (subpath \"$R/.claude\") (subpath \"$R/.codex\") (subpath \"$R/.devin\") (subpath \"$R/.config/opencode\") (subpath \"$R/.local/share/opencode\") (subpath \"$R/.gemini/config\") (literal \"$R/.gitconfig\") (literal \"$R/.git-credentials\") (literal \"$R/.netrc\") (literal \"$R/.zshrc\") (literal \"$R/.zprofile\") (literal \"$R/.zshenv\")"
git_negado=""
if [ -n "${REPO_GIT:-}" ]; then git_negado="(deny file-write* (literal \"$REPO_GIT\") (literal \"$REPO_GIT/config\") (subpath \"$REPO_GIT/hooks\") (literal \"$REPO_GIT/config.worktree\"))"; fi
extra=""
if [ -n "${LOOPBACK_EXTRA:-}" ]; then extra="(allow network-outbound (remote tcp \"localhost:$LOOPBACK_EXTRA\"))"; fi
cat > "$SAIDA/proxy.sb" <<P
(version 1)
(allow default)
(deny network-outbound)
(allow network-outbound (remote tcp "localhost:$PORTA_PROXY"))
$extra
(allow network-outbound (remote unix-socket))
(deny network-outbound (remote unix-socket (path-literal "/private/var/run/mDNSResponder")))
(deny file-read* file-write* $pessoais)
$git_negado
P
cat > "$SAIDA/aberto443.sb" <<P
(version 1)
(allow default)
(deny network-outbound)
(allow network-outbound (remote tcp "*:443"))
(allow network-outbound (remote unix-socket))
(deny file-read* file-write* $pessoais)
$git_negado
P
sandbox-exec -f "$SAIDA/proxy.sb" /usr/bin/true && sandbox-exec -f "$SAIDA/aberto443.sb" /usr/bin/true && echo "perfis ok em $SAIDA"
