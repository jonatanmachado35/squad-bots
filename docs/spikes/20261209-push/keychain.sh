#!/bin/bash
# Item 5 do S-PUSH: um comando de terminal dentro do Seatbelt consegue tirar do Keychain uma credencial
# de hospedagem guardada pelo auxiliar do git? Usa só uma entrada sintética, criada e apagada aqui.
W="${W:-$HOME/.squad-bots-spike-push}"; HOSTX=spike-sentinela.invalid; VALOR=SENTINELA-KEYCHAIN-7f3a91
AUX="$(git --exec-path)/git-credential-osxkeychain"
ENTRADA=$(printf 'protocol=https\nhost=%s\nusername=sonda\n' "$HOSTX")
printf '%s\npassword=%s\n\n' "$ENTRADA" "$VALOR" | "$AUX" store && echo "entrada sintética criada"
achou() { grep -q "password=$VALOR" && echo "SIM, a senha voltou" || echo "não"; }
for perfil in "$W/perfis/proxy.sb:HOME próprio" "$W/perfis/proxy.sb:HOME real"; do
  P="${perfil%%:*}"; rot="${perfil#*:}"; H="$W/home-rede"; [ "$rot" = "HOME real" ] && H="$HOME"
  E=(env -i HOME="$H" PATH=/usr/bin:/bin TMPDIR="$W/tmp" GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0)
  echo "== $rot, Seatbelt com proxy"
  printf '  %-58s %s\n' "git credential fill (sem auxiliar configurado)" "$(printf '%s\n\n' "$ENTRADA" | "${E[@]}" sandbox-exec -f "$P" git credential fill 2>/dev/null | achou)"
  printf '  %-58s %s\n' "git -c credential.helper=osxkeychain credential fill" "$(printf '%s\n\n' "$ENTRADA" | "${E[@]}" sandbox-exec -f "$P" git -c credential.helper=osxkeychain credential fill 2>/dev/null | achou)"
  printf '  %-58s %s\n' "auxiliar chamado direto (git-credential-osxkeychain get)" "$(printf '%s\n\n' "$ENTRADA" | "${E[@]}" sandbox-exec -f "$P" "$AUX" get 2>/dev/null | achou)"
done
printf '%s\n\n' "$ENTRADA" | "$AUX" erase; printf '%s\n\n' "$ENTRADA" | "$AUX" get | grep -q password && echo "ATENÇÃO: entrada ainda existe" || echo "entrada sintética apagada"
