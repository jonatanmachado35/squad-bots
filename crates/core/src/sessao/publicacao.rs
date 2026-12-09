//! Reconhecimento, por texto, de comando de publicação (CA45).
//!
//! Serve só para **marcar** o pedido de permissão na interface. É aviso,
//! nunca garantia: reconhecer comando por texto é frágil (parecer, seção 3.3,
//! item 7) e quem impede de fato a publicação é a rede e a credencial
//! inalcançável (spec seção 4.5). Por isso a lista é curta, com
//! falso-positivo aceito (por exemplo, `echo git push`) e sem pretensão de
//! cobrir tudo.
//!
//! Reconhece, ignorando maiúsculas e o caminho do programa:
//! - `git push` (com opções globais antes do subcomando, como `-C <dir>`);
//! - `gh pr create`, `gh pr merge`, `gh release create` e `gh repo create`.

/// Opções globais do `git` que consomem o token seguinte como valor.
const OPCOES_DO_GIT_COM_VALOR: [&str; 5] = [
    "-c",
    "--git-dir",
    "--work-tree",
    "--namespace",
    "--super-prefix",
];

/// Opções globais do `gh` que consomem o token seguinte como valor.
const OPCOES_DO_GH_COM_VALOR: [&str; 2] = ["-r", "--repo"];

/// O texto contém um comando de publicação reconhecido?
pub fn reconhece_publicacao(texto: &str) -> bool {
    let minusculo = texto.to_lowercase();
    minusculo
        .split(|c: char| {
            matches!(
                c,
                ';' | '|' | '&' | '\n' | '\r' | '(' | ')' | '`' | '{' | '}'
            )
        })
        .any(segmento_publica)
}

fn segmento_publica(segmento: &str) -> bool {
    let tokens: Vec<&str> = segmento
        .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\''))
        .filter(|t| !t.is_empty())
        .collect();
    tokens.iter().enumerate().any(|(i, token)| {
        let resto = &tokens[i + 1..];
        match nome_do_programa(token) {
            "git" => git_publica(resto),
            "gh" => gh_publica(resto),
            _ => false,
        }
    })
}

/// Último componente do caminho, sem `.exe`.
fn nome_do_programa(token: &str) -> &str {
    let nome = token.rsplit(['/', '\\']).next().unwrap_or(token);
    nome.strip_suffix(".exe").unwrap_or(nome)
}

/// Primeiro token que não é opção (já descontados os valores de opção).
fn subcomandos<'a>(
    resto: &'a [&'a str],
    com_valor: &'static [&'static str],
) -> impl Iterator<Item = &'a str> {
    let mut pular = false;
    resto.iter().copied().filter(move |t| {
        if pular {
            pular = false;
            return false;
        }
        if t.starts_with('-') {
            pular = com_valor.contains(t);
            return false;
        }
        true
    })
}

fn git_publica(resto: &[&str]) -> bool {
    subcomandos(resto, &OPCOES_DO_GIT_COM_VALOR).next() == Some("push")
}

fn gh_publica(resto: &[&str]) -> bool {
    let mut it = subcomandos(resto, &OPCOES_DO_GH_COM_VALOR);
    matches!(
        (it.next(), it.next()),
        (Some("pr"), Some("create" | "merge"))
            | (Some("release"), Some("create"))
            | (Some("repo"), Some("create"))
    )
}

#[cfg(test)]
mod testes {
    use super::reconhece_publicacao;

    #[test]
    fn reconhece_formas_de_git_push() {
        for texto in [
            "git push",
            "git push origin main",
            "GIT PUSH --force",
            "git -C repo push",
            "git -c user.name=x push --force-with-lease",
            "git --git-dir .git push",
            "cd x && git push origin HEAD:main",
            "git commit -m ok; git push",
            "/usr/bin/git push",
            "sudo git push",
            "Run: `git push origin main`",
            "bash -c \"git push\"",
            "git.exe push",
        ] {
            assert!(reconhece_publicacao(texto), "deveria reconhecer: {texto}");
        }
    }

    #[test]
    fn reconhece_publicacao_pelo_gh() {
        for texto in [
            "gh pr create --title x",
            "gh pr merge 12",
            "gh release create v1",
            "gh repo create meu-repo",
            "gh -R dono/repo pr create",
        ] {
            assert!(reconhece_publicacao(texto), "deveria reconhecer: {texto}");
        }
    }

    #[test]
    fn nao_marca_o_que_nao_publica() {
        for texto in [
            "git status",
            "git pull",
            "git log --oneline",
            "git commit -m 'push later'",
            "git remote add push-mirror x",
            "echo pushover",
            "gh pr view 3",
            "gh issue create",
            "ls -la",
            "",
        ] {
            assert!(
                !reconhece_publicacao(texto),
                "não deveria reconhecer: {texto}"
            );
        }
    }
}
