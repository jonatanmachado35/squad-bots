#!/usr/bin/env bash
#
# Portão de qualidade local das PRs.
#
# PARA QUE SERVE: roda na máquina do dono, antes de abrir cada PR, as mesmas
# verificações do `.github/workflows/build.yml`, na mesma ordem: toolchain,
# versão do cargo-deny, `cargo fmt --check`, clippy com `-D warnings`, busca
# de literal de caminho absoluto, build, testes e `cargo deny check`. A PR só
# é aberta com ele verde.
#
# POR QUE EXISTE: o GitHub Actions não roda nesta conta (plano gratuito, os
# jobs não iniciam por bloqueio de cobrança). Enquanto for assim, este script
# substitui o `build.yml` como portão. O `build.yml` continua no repositório
# e é a referência: os comentários de lá explicam cada opção usada aqui
# (`--locked` no clippy como primeira resolução de dependências, `-D warnings`,
# a guarda de comentário do grep, o `cargo deny` bloqueante).
#
# LIMITAÇÃO: roda só no sistema desta máquina. Não há a matriz
# macOS/Windows/Linux do `build.yml`, então o CA22 (quebrar cedo qualquer
# dependência de um sistema só) NÃO é exercido localmente. Também ficam de
# fora os passos que só fazem sentido no runner: dependências apt, cache,
# relatório JSON publicado como artefato, e as variáveis
# `CARGO_PROFILE_DEV_DEBUG`/`CARGO_INCREMENTAL` (economia de cache do runner).
#
# MUDAM JUNTOS: este script e o `build.yml`. Passo novo, opção nova ou padrão
# novo num deles entra no outro na mesma PR. A versão do cargo-deny tem fonte
# única: a variável `VERSAO_CARGO_DENY` do `build.yml`, lida daqui.
#
# O QUE ELE NÃO FAZ: não instala nada, não faz commit nem push, não altera a
# árvore (confere o `git status --porcelain` antes e depois). Rede, só a que o
# próprio cargo e o cargo-deny fazem (registro de crates e base RustSec).
#
# USO: ./scripts/portao.sh (funciona de qualquer subpasta do repositório).
# Roda todos os passos mesmo que um falhe, mostra um resumo no fim e sai com
# código 0 só se todos passaram.
#
# Compatível com o bash 3.2 do macOS: sem arrays associativos, sem mapfile.

set -uo pipefail

RAIZ=$(git rev-parse --show-toplevel 2>/dev/null) || {
  echo "portao: execute dentro do repositório (git rev-parse falhou)." >&2
  exit 2
}
cd "$RAIZ" || exit 2

WORKFLOW=".github/workflows/build.yml"
RESUMO=""
FALHAS=0

titulo() {
  printf '\n==> %s\n' "$1"
}

registrar() {
  # $1 = nome do passo, $2 = código de saída
  if [ "$2" -eq 0 ]; then
    RESUMO="${RESUMO}  passou  $1
"
  else
    RESUMO="${RESUMO}  FALHOU  $1
"
    FALHAS=$((FALHAS + 1))
  fi
}

passo() {
  # $1 = nome do passo; o restante é o comando
  local nome=$1
  shift
  titulo "$nome"
  "$@"
  local rc=$?
  registrar "$nome" "$rc"
  return 0
}

# --- Passos -----------------------------------------------------------------

conferir_toolchain() {
  rustup show active-toolchain &&
    rustc --version &&
    cargo --version &&
    cargo fmt --version &&
    cargo clippy --version
}

DENY_OK=1
conferir_cargo_deny() {
  local esperada instalada
  esperada=$(sed -n 's/^[[:space:]]*VERSAO_CARGO_DENY:[[:space:]]*\([^[:space:]#]*\).*$/\1/p' "$WORKFLOW" | head -n 1)
  if [ -z "$esperada" ]; then
    echo "Não achei VERSAO_CARGO_DENY em $WORKFLOW."
    DENY_OK=0
    return 1
  fi
  echo "Versão esperada (de $WORKFLOW): $esperada"
  if ! instalada=$(cargo deny --version 2>/dev/null); then
    echo "cargo-deny não está instalado. Instale com:"
    echo "  cargo install --locked cargo-deny --version $esperada"
    DENY_OK=0
    return 1
  fi
  echo "Instalada: $instalada"
  if [ "$instalada" != "cargo-deny $esperada" ]; then
    echo "Versão divergente. Instale a versão do $WORKFLOW com:"
    echo "  cargo install --locked cargo-deny --version $esperada"
    DENY_OK=0
    return 1
  fi
  return 0
}

# Mesmo padrão e mesma guarda de comentário do passo
# "Nenhum literal de caminho absoluto no código" do build.yml.
conferir_caminho_absoluto() {
  local PADRAO ALVOS ACHADOS
  PADRAO='(/Users/|/home/|/private/|[A-Za-z]:\\)'
  ALVOS=""
  [ -d crates ] && ALVOS="$ALVOS crates"
  [ -d src-tauri/src ] && ALVOS="$ALVOS src-tauri/src"
  if [ -z "$ALVOS" ]; then
    echo "Nenhum diretório de código a verificar."
    return 0
  fi
  # $ALVOS sem aspas de propósito: são nomes fixos, sem espaço.
  # shellcheck disable=SC2086
  ACHADOS=$(grep -rnE "$PADRAO" --include='*.rs' $ALVOS \
    | grep -vE '^[^:]+:[0-9]+:[[:space:]]*//' || true)
  if [ -n "$ACHADOS" ]; then
    echo "$ACHADOS"
    echo "ERRO: literal de caminho absoluto em código de produção." \
      "Caminho é configuração ou vem do sistema, nunca constante do" \
      "código: um caminho da máquina de quem escreveu quebra nos" \
      "outros dois sistemas da matriz. Se a linha acima for" \
      "documentação, mova-a para um comentário iniciado por '//'."
    return 1
  fi
  echo "Nenhum literal de caminho absoluto em crates/ nem src-tauri/src/."
}

rodar_cargo_deny() {
  if [ "$DENY_OK" -ne 1 ]; then
    echo "Não rodou: cargo-deny ausente ou em versão divergente (veja o passo da versão)."
    return 1
  fi
  cargo deny --locked check
}

# --- Execução ---------------------------------------------------------------

ARVORE_ANTES=$(git status --porcelain)

passo "toolchain (rust-toolchain.toml)" conferir_toolchain
passo "versão do cargo-deny" conferir_cargo_deny
passo "cargo fmt --check" cargo fmt --check
passo "cargo clippy --all-targets --locked -- -D warnings" \
  cargo clippy --all-targets --locked -- -D warnings
passo "nenhum literal de caminho absoluto" conferir_caminho_absoluto
passo "cargo build --workspace --locked" cargo build --workspace --locked
# `--no-fail-fast`: um binário de teste que falha não aborta os demais —
# todos os crates do workspace são exercitados e as falhas aparecem de uma
# vez; o cargo ainda sai com erro no fim se algum falhou. Sem ele, uma
# suíte flaky (a `medicao`) escondia se o `squad_core` passava.
passo "cargo test --workspace --locked --no-fail-fast" \
  cargo test --workspace --locked --no-fail-fast
# Portão N1 (decisão 2026-12-23): toda versão declarada medida num perfil
# do catálogo precisa de registro completo em `docs/conformidade`. O
# passo é portátil (só lê arquivos) — igual no `build.yml`.
passo "registros de conformidade (portão N1)" \
  cargo run --locked -p squad_conformidade --bin conformidade -- \
  --conferir-registros --raiz "$RAIZ"
passo "cargo deny --locked check" rodar_cargo_deny

titulo "árvore intacta (git status --porcelain antes e depois)"
ARVORE_DEPOIS=$(git status --porcelain)
if [ "$ARVORE_ANTES" = "$ARVORE_DEPOIS" ]; then
  echo "Árvore igual ao início."
  registrar "árvore intacta" 0
else
  echo "A árvore mudou durante a execução:"
  echo "antes:"
  echo "$ARVORE_ANTES"
  echo "depois:"
  echo "$ARVORE_DEPOIS"
  registrar "árvore intacta" 1
fi

printf '\n==> Resumo\n%s' "$RESUMO"
if [ "$FALHAS" -eq 0 ]; then
  echo "Portão VERDE: todos os passos passaram."
  exit 0
fi
echo "Portão VERMELHO: $FALHAS passo(s) falharam."
exit 1
