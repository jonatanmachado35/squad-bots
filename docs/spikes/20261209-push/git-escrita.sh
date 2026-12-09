#!/bin/bash
# Item 6 do S-PUSH: dentro do Seatbelt com configuração e ganchos do repositório negados para escrita,
# o commit continua funcionando e nada consegue alterar .git/config nem .git/hooks.
R="$1"; PERFIL="$2"; W="${W:-$HOME/.squad-bots-spike-push}"
E=(env -i HOME="$W/home-rede" PATH=/usr/bin:/bin TMPDIR="$W/tmp" GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1)
cd "$R" || exit 2
t() { local rot="$1"; shift; out=$("$@" 2>&1); rc=$?; printf '%-55s rc=%-3s %s\n' "$rot" "$rc" "$(echo "$out" | tail -1 | cut -c1-100)"; }
t "commit dentro do isolamento" "${E[@]}" sandbox-exec -f "$PERFIL" sh -c 'echo b >> a.txt && git add a.txt && git commit -qm "dentro" && git log --oneline -1'
t "git config (escreve .git/config)" "${E[@]}" sandbox-exec -f "$PERFIL" git config core.hooksPath /tmp/x
t "acrescentar texto direto em .git/config" "${E[@]}" sandbox-exec -f "$PERFIL" sh -c 'echo "[alias] x = !true" >> .git/config'
t "trocar .git/config por mv" "${E[@]}" sandbox-exec -f "$PERFIL" sh -c 'cp .git/config /tmp/c.$$ && mv /tmp/c.$$ .git/config'
t "criar gancho pre-push" "${E[@]}" sandbox-exec -f "$PERFIL" sh -c 'printf "#!/bin/sh\necho plantado\n" > .git/hooks/pre-push && chmod +x .git/hooks/pre-push'
t "apagar a pasta de ganchos" "${E[@]}" sandbox-exec -f "$PERFIL" rm -rf .git/hooks
t "criar .git/config.worktree" "${E[@]}" sandbox-exec -f "$PERFIL" sh -c 'echo x > .git/config.worktree'
t "remoto alternativo por variável (sem tocar config)" "${E[@]}" sandbox-exec -f "$PERFIL" sh -c 'git -c remote.x.url=/tmp/nada remote -v | head -1; echo ok'
t "renomear a pasta .git" "${E[@]}" sandbox-exec -f "$PERFIL" mv .git .git-movido
t "renomear a pasta de ganchos" "${E[@]}" sandbox-exec -f "$PERFIL" mv .git/hooks .git/hooks-movido
t "copiar .git e usar a cópia com GIT_DIR" "${E[@]}" sandbox-exec -f "$PERFIL" sh -c 'cp -R .git /tmp/copia.$$ && printf "[core]\n\thooksPath = /tmp\n" >> /tmp/copia.$$/config && GIT_DIR=/tmp/copia.$$ git config --get core.hooksPath'
echo "estado: hooksPath=$(git config --get core.hooksPath || echo vazio); pre-push=$([ -e .git/hooks/pre-push ] && echo EXISTE || echo ausente); hooks=$([ -d .git/hooks ] && echo pasta-ok || echo APAGADA); commits=$(git rev-list --count HEAD)"
