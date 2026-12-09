#!/bin/bash
# Itens 1 a 3 do S-PUSH, sem credencial real: alcance de rede da hospedagem por HTTPS e por SSH na 443.
# Usa repositório público só para leitura (ls-remote): se o alcance existe, um push com credencial também passaria pela rede.
W="${W:-$HOME/.squad-bots-spike-push}"; P="$W/perfis"; PORTA="${PORTA_PROXY:-18443}"
ENV=(env -i HOME="$W/home-rede" PATH=/usr/bin:/bin TMPDIR="$W/tmp" GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0)
mkdir -p "$W/home-rede"
t() { local rot="$1"; shift; out=$("$@" 2>&1); rc=$?; printf '%-62s rc=%-3s %s\n' "$rot" "$rc" "$(echo "$out" | tail -1 | cut -c1-110)"; }
SSH="ssh -o BatchMode=yes -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=8 -i $W/chaves/sintetica -p 443 git@ssh.github.com"
for perfil in proxy aberto443; do
  echo "== perfil $perfil"
  t "HTTPS hospedagem, sem variável de proxy" "${ENV[@]}" sandbox-exec -f "$P/$perfil.sb" git ls-remote https://github.com/git/git HEAD
  t "HTTPS hospedagem, com HTTPS_PROXY" "${ENV[@]}" HTTPS_PROXY=http://localhost:$PORTA sandbox-exec -f "$P/$perfil.sb" git ls-remote https://github.com/git/git HEAD
  t "SSH na 443 com chave sintética" "${ENV[@]}" sandbox-exec -f "$P/$perfil.sb" $SSH
  t "provedor de IA pelo proxy (api.anthropic.com)" "${ENV[@]}" sandbox-exec -f "$P/$perfil.sb" curl -s -o /dev/null -w '%{http_code}' -x http://localhost:$PORTA https://api.anthropic.com/
  t "IP literal direto na 443 (140.82.112.3)" "${ENV[@]}" sandbox-exec -f "$P/$perfil.sb" curl -s -o /dev/null -m 8 -w '%{http_code}' -k https://140.82.112.3/
done
