# Spike 20261118-C: ambiente do processo filho (CA31)

Subpágina de `spikes/spike-20261118-isolamento-e-claude.md`.

## Ambiente

- Rust/cargo usados por caminho absoluto: `~/.rustup/toolchains/stable-aarch64-apple-darwin/bin/{rustc,cargo}`, versão `rustc 1.93.0 (254b59607 2026-01-19)`, `cargo 1.93.0 (083ac5135 2025-12-15)`. Toolchain órfã pré-existente, não instalei nada novo no sistema; só exportei PATH na sessão do comando.
- Projeto cargo temporário criado com `cargo new spike_env --bin`, dependência `tokio = { version = "1", features = ["process", "rt", "rt-multi-thread", "macros"] }`. Versão resolvida: `tokio v1.54.1`. **Baixar essa crate do crates.io dentro do projeto cargo temporário é o único download feito neste spike, dentro do permitido explicitamente nas regras da delegação ("Baixar crates dentro de um projeto cargo temporário é aceitável no Spike C; registre isso").**
- `cargo build --release` funcionou sem erro, compilação em ~8-12s.

Nota: o servidor MCP de memória reiniciou a sessão no meio deste spike (TMPDIR anterior foi limpo pelo sistema), então o binário e o `Cargo.lock` originais se perderam; reconstruí o mesmo spike do zero numa nova pasta temporária com código equivalente, e repeti os testes essenciais. Os resultados abaixo combinam as duas rodadas (idênticas em substância).

## Código Rust do spike (descartável)

`Cargo.toml`:
```toml
[package]
name = "spike_env"
version = "0.1.0"
edition = "2024"

[dependencies]
tokio = { version = "1", features = ["process", "rt", "rt-multi-thread", "macros"] }
```

`src/main.rs` (versão final usada para os testes decisivos; a primeira rodada, perdida no restart, tinha um subcomando `remove VAR` adicional que testava a lista completa `HOME,PATH,USER,LANG,TMPDIR,TERM,SHELL` removendo uma variável por vez — os resultados dessa rodada estão registrados abaixo mesmo sem o binário):

```rust
use tokio::process::Command;

async fn run_with_env_allowlist(
    program: &str,
    args: &[&str],
    allowlist: &[&str],
) -> std::io::Result<std::process::Output> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    cmd.env_clear(); // remove TODO o ambiente herdado do pai, inclusive a sentinela
    for key in allowlist {
        if let Ok(val) = std::env::var(key) {
            cmd.env(key, val);
        }
    }
    cmd.output().await
}

#[tokio::main]
async fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    match mode.as_str() {
        "env_dump" => {
            let allowlist = vec!["PATH"];
            let out = run_with_env_allowlist("/usr/bin/env", &[], &allowlist)
                .await
                .expect("falhou ao rodar /usr/bin/env");
            let stdout = String::from_utf8_lossy(&out.stdout);
            println!("--- env do filho (allowlist={:?}) ---", allowlist);
            println!("{}", stdout);
            println!("SENTINELA_PRESENTE_NO_FILHO={}", stdout.contains("SQUADBOTS_SENTINEL"));
        }
        "custom" => {
            let allowlist: Vec<String> = std::env::args().skip(2).collect();
            let allowlist_ref: Vec<&str> = allowlist.iter().map(|s| s.as_str()).collect();
            let out = run_with_env_allowlist(
                "claude",
                &["-p", "--output-format", "json", "--max-budget-usd", "0.05",
                  "--no-session-persistence", "responda apenas a palavra OK"],
                &allowlist_ref,
            ).await;
            match out {
                Ok(o) => {
                    println!("exit_status={:?}", o.status);
                    println!("stdout={}", String::from_utf8_lossy(&o.stdout));
                    println!("stderr={}", String::from_utf8_lossy(&o.stderr));
                }
                Err(e) => println!("ERRO_AO_EXECUTAR={:?}", e),
            }
        }
        _ => eprintln!("uso: spike_env <env_dump|custom VAR1 VAR2 ...>"),
    }
}
```

## (a) Prova: filho não recebe a sentinela do app pai

Com `SQUADBOTS_SENTINEL=<valor falso>` exportada no ambiente do processo pai (shell), chamando `/usr/bin/env` via `tokio::process::Command` com `env_clear()` + allowlist (`["PATH"]` na versão final; `["HOME","PATH","USER","LANG","TMPDIR","TERM","SHELL"]` na primeira rodada):

```
--- env do filho (allowlist=["PATH"]) ---
PATH=~/.rustup/toolchains/stable-aarch64-apple-darwin/bin:...(resto do PATH)...
SENTINELA_PRESENTE_NO_FILHO=false
```

**Confirmado nas duas rodadas: a variável sentinela do app pai nunca aparece no ambiente do filho.** `env_clear()` do tokio funciona exatamente como documentado — o filho só recebe exatamente as variáveis explicitamente repassadas via `.env(key, val)`.

## (b) Prova: `claude -p` ainda funciona com a lista mínima

### Primeira rodada (perdida, mas resultado registrado): lista completa

Com `allowlist = ["HOME", "PATH", "USER", "LANG", "TMPDIR", "TERM", "SHELL"]`: `claude -p` funcionou, `exit_status=0`, `result:"OK"`, custo real ~$0.049.

### Remoção metódica, uma variável por vez (primeira rodada)

| Variável removida | Resultado |
|---|---|
| `TERM` | funcionou (`result:"OK"`) |
| `SHELL` | funcionou (`result:"OK"`) |
| `LANG` | funcionou (`result:"OK"`) |
| `TMPDIR` | funcionou (`result:"OK"`) |
| `USER` | funcionou (`result:"OK"`) |
| `HOME` | **funcionou** (`result:"OK"`) — surpreendente, repetido duas vezes para confirmar, resultado consistente |
| `PATH` | **falhou antes mesmo de chamar a API**: `panicked ... Os { code: 2, kind: NotFound, message: "No such file or directory" }` — o `tokio::process::Command::new("claude")` não consegue localizar o binário `claude` por nome sem `PATH` (ele não é chamado por caminho absoluto neste spike) |

### Segunda rodada (após restart, repetida para confirmar): só `PATH`

```
rodando claude -p com allowlist CUSTOM=["PATH"]
exit_status=ExitStatus(unix_wait_status(0))
stdout={"...,"result":"OK",...}
stderr=
```

Repetido duas vezes, resultado idêntico e reprodutível (`"result":"OK"` em ambas). Com **zero variáveis** (allowlist vazia): `ERRO_AO_EXECUTAR=Os { code: 2, kind: NotFound, ... }` (falha de `exec`, nem chega a tentar autenticar).

## Conclusão (CA31)

- **`PATH` é a única variável estritamente necessária** para este teste trivial de `claude -p` funcionar, *quando o processo é lançado chamando `claude` por nome* (dependendo de resolução via `PATH`). Se o squad-bots lançar o processo pelo **caminho absoluto** do binário (ex.: `/Users/<dev>/.local/bin/claude`, resolvido uma vez no setup do projeto, não via `PATH` em runtime), é plausível que nem `PATH` seja necessário — **isso não foi testado neste spike** (ficou faltando por causa do restart do servidor truncar o tempo disponível) e fica como lacuna explícita.
- `HOME` não ser necessário para esse teste trivial contraria a intuição (o Spike A mostrou que sem liberar `~/.claude.json`/`~/.claude/` no Seatbelt o login falha) — a explicação mais provável é que, **fora do Seatbelt**, o processo ainda enxerga o sistema de arquivos inteiro normalmente (este spike não combina `env_clear` com Seatbelt), então ele consegue localizar o keychain/config via chamadas de sistema que não dependem da variável de ambiente `HOME` em si (ex.: `getpwuid()` resolve o home directory do usuário pelo UID do processo, não pela env var `HOME`). **Isso significa que remover `HOME` do ambiente não isola o acesso ao `~/.claude*` real do dono** — só removê-la do ambiente não é suficiente para forçar isolamento de configuração; é preciso de fato apontar para um diretório diferente (ex.: uma variável tipo `CLAUDE_CONFIG_DIR`, não testada, ou rodar sob um usuário/HOME diferente de verdade) se o objetivo for isolar a sessão do `claude` da configuração pessoal do dono.
- **Login via Keychain continua funcionando só com `PATH`** (que nem é usado para o login, só para localizar o binário) — na prática, **sem restringir o ambiente, o filho local continua enxergando o keychain e a configuração reais do dono independentemente das env vars repassadas**, porque o acesso ao keychain do macOS é por usuário do SO, não por variável de ambiente. Isso é consistente com o achado do Spike A de que restringir *arquivos* (via Seatbelt) é o controle que realmente importa para isolar `~/.claude*`; restringir *variáveis de ambiente* (CA31) protege contra vazamento de segredos específicos do app (como a sentinela), mas não isola a sessão do `claude` da configuração pessoal do dono — essas são duas camadas de defesa complementares, não substituíveis uma pela outra.

### Lista mínima recomendada para `variaveis_ambiente_filho` no `projeto.toml` (CA31), com ressalvas

Com base no testado: `PATH` é indispensável se o binário for chamado por nome. Recomendo manter também `HOME`, `USER`, `LANG`, `TMPDIR`, `TERM`, `SHELL` na lista padrão mesmo sem terem se provado estritamente necessários neste teste trivial, porque (a) o Spike A mostrou que o Seatbelt (camada de arquivo, não de env) é quem decide se `~/.claude*` é acessível, e tirar essas variáveis do ambiente não protege nada adicional nesse quesito; (b) um teste mais realista (edição de arquivo, rodar `comando_verificacao`, etc.) pode depender de `TMPDIR`/`LANG`/`SHELL` de formas que este teste trivial de "diga OK" não exercitou. **Recomendo ao dono validar a lista mínima de novo com um cenário mais realista (edição + verificação) antes de fechar o valor padrão de `variaveis_ambiente_filho`.**
