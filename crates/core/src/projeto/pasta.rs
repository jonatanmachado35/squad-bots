//! Validação da pasta de trabalho do projeto sob demanda (CA37).
//!
//! A canonização do caminho (resolver link simbólico, obter o caminho real)
//! é responsabilidade do adaptador (TSR seção 6.1: "a canonização é do
//! adaptador"). Este módulo não faz I/O: recebe sempre caminhos já
//! canônicos, dentro de um [`ContextoDaPasta`] montado pelo chamador, e
//! decide por regra pura se a pasta pode ser aceita.
//!
//! Regras de recusa (spec seção 1, CA37): raiz do sistema; pasta pessoal do
//! usuário inteira; pasta que contém ou está dentro da pasta de dados do
//! app; pasta que contém ou está dentro de uma pasta sensível do `HOME`;
//! pasta igual, ancestral ou descendente da pasta de outro projeto;
//! caractere não suportado no caminho; e, pela decisão do dono registrada
//! no TSR seção 12.1 (decisão 2), pasta que é subpasta de um repositório
//! `git` maior (precisa ser a raiz do repositório ou de um worktree).

use std::fmt;
use std::path::{Path, PathBuf};

/// Onde a pasta está em relação a um repositório `git`, como o adaptador
/// calculou (por exemplo, `git rev-parse --show-toplevel`).
///
/// TSR seção 12.1, decisão 2: "o `git` sobe à raiz do repositório e o
/// commit falha (falha fechada)". Por isso o cadastro exige que a pasta,
/// quando estiver num repositório, seja a raiz dele ou de um worktree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PosicaoNoRepositorio {
    /// A pasta não está dentro de nenhum repositório `git`.
    ForaDeRepositorio,
    /// A pasta é a raiz do repositório, ou a raiz de um worktree dele.
    Raiz,
    /// A pasta é uma subpasta de um repositório maior. Recusada.
    Subpasta,
}

/// Tudo o que a validação (CA37) precisa saber, já resolvido pelo
/// adaptador. Nenhum campo é lido do disco por este módulo; todo caminho
/// aqui é canônico (sem link simbólico).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextoDaPasta {
    /// Caminho canônico da pasta candidata.
    pub pasta: PathBuf,
    /// `HOME` real canônico do usuário.
    pub home_do_usuario: PathBuf,
    /// Pasta de dados do app (onde moram os outros projetos e o estado).
    pub dados_do_app: PathBuf,
    /// Pastas sensíveis do `HOME` (chaves SSH, configuração e credenciais
    /// do `git`, CLI da hospedagem, arquivos de início do shell). Já
    /// canônicas.
    pub pastas_sensiveis: Vec<PathBuf>,
    /// Pastas de trabalho (já canônicas) dos outros projetos já
    /// cadastrados, para a regra de sobreposição (regra 4 inegociável).
    pub outros_projetos: Vec<PathBuf>,
    pub posicao_no_repositorio: PosicaoNoRepositorio,
}

/// Falha de validação da pasta (CA37). Cada variante nomeia o motivo (CA1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroDePasta {
    /// A pasta é a raiz do sistema de arquivos.
    Raiz,
    /// A pasta é o `HOME` do usuário, ou um ancestral dele (o conteúdo
    /// inteiro do `HOME` ficaria exposto).
    PastaPessoalDoUsuario,
    /// A pasta contém, ou está dentro, da pasta de dados do app.
    SobreposicaoComDadosDoApp,
    /// A pasta contém, ou está dentro, de uma pasta sensível do `HOME`.
    SobreposicaoComPastaSensivel { pasta_sensivel: PathBuf },
    /// A pasta é igual, ancestral ou descendente da pasta de outro projeto.
    SobreposicaoComOutroProjeto { outro: PathBuf },
    /// Caractere que o gerador do perfil SBPL não suporta no caminho
    /// (aspas, barra invertida ou caractere de controle).
    CaractereNaoSuportado { caractere: char },
    /// Decisão do dono (TSR 12.1, decisão 2): a pasta é subpasta de um
    /// repositório `git` maior.
    SubpastaDeRepositorio,
}

impl fmt::Display for ErroDePasta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Raiz => f.write_str("a pasta não pode ser a raiz do sistema de arquivos"),
            Self::PastaPessoalDoUsuario => {
                f.write_str("a pasta não pode ser, nem conter, a pasta pessoal (HOME) inteira")
            }
            Self::SobreposicaoComDadosDoApp => {
                f.write_str("a pasta contém, ou está dentro, da pasta de dados do app")
            }
            Self::SobreposicaoComPastaSensivel { pasta_sensivel } => write!(
                f,
                "a pasta contém, ou está dentro, de uma pasta sensível ({})",
                pasta_sensivel.display()
            ),
            Self::SobreposicaoComOutroProjeto { outro } => write!(
                f,
                "a pasta é igual, ancestral ou descendente da pasta de outro projeto ({})",
                outro.display()
            ),
            Self::CaractereNaoSuportado { caractere } => write!(
                f,
                "o caminho tem um caractere não suportado ({})",
                descrever_caractere(*caractere)
            ),
            Self::SubpastaDeRepositorio => f.write_str(
                "a pasta é subpasta de um repositório git maior; precisa ser a raiz do \
                 repositório ou de um worktree",
            ),
        }
    }
}

impl std::error::Error for ErroDePasta {}

fn descrever_caractere(c: char) -> String {
    match c {
        '"' => "aspas duplas".to_string(),
        '\\' => "barra invertida".to_string(),
        '\n' | '\r' => "quebra de linha".to_string(),
        outro => format!("caractere de controle U+{:04X}", u32::from(outro)),
    }
}

/// Mesmo critério do gerador do perfil SBPL (`squad_adapters`): aspas,
/// barra invertida e qualquer caractere de controle (o que inclui quebra
/// de linha) não são aceitos no caminho.
fn caractere_nao_suportado(c: char) -> bool {
    c == '"' || c == '\\' || c.is_control()
}

/// `a` é igual a `b`, ou um é ancestral do outro.
fn sobrepoe(a: &Path, b: &Path) -> bool {
    a == b || a.starts_with(b) || b.starts_with(a)
}

/// Valida a pasta candidata contra as regras do CA37. Recebe o primeiro
/// motivo de recusa encontrado (ordem: raiz, caractere, pasta pessoal,
/// dados do app, pasta sensível, outro projeto, posição no repositório).
pub fn validar(ctx: &ContextoDaPasta) -> Result<(), ErroDePasta> {
    if ctx.pasta == Path::new("/") {
        return Err(ErroDePasta::Raiz);
    }
    if let Some(c) = ctx
        .pasta
        .to_string_lossy()
        .chars()
        .find(|c| caractere_nao_suportado(*c))
    {
        return Err(ErroDePasta::CaractereNaoSuportado { caractere: c });
    }
    if ctx.pasta == ctx.home_do_usuario || ctx.home_do_usuario.starts_with(&ctx.pasta) {
        return Err(ErroDePasta::PastaPessoalDoUsuario);
    }
    if sobrepoe(&ctx.pasta, &ctx.dados_do_app) {
        return Err(ErroDePasta::SobreposicaoComDadosDoApp);
    }
    for sensivel in &ctx.pastas_sensiveis {
        if sobrepoe(&ctx.pasta, sensivel) {
            return Err(ErroDePasta::SobreposicaoComPastaSensivel {
                pasta_sensivel: sensivel.clone(),
            });
        }
    }
    for outro in &ctx.outros_projetos {
        if sobrepoe(&ctx.pasta, outro) {
            return Err(ErroDePasta::SobreposicaoComOutroProjeto {
                outro: outro.clone(),
            });
        }
    }
    if ctx.posicao_no_repositorio == PosicaoNoRepositorio::Subpasta {
        return Err(ErroDePasta::SubpastaDeRepositorio);
    }
    Ok(())
}

/// Arquivo dentro da pasta cujo nome casa um padrão de arquivo de segredo e
/// cuja contagem de hardlinks é maior que 1 (TSR seção 12.1, decisão 1): um
/// hardlink criado fora da sessão para um segredo é lido pelo isolamento por
/// outro nome, porque o Seatbelt decide por caminho. Casar o padrão e ler a
/// contagem de hardlinks (`nlink`) é I/O, feito pelo adaptador; este tipo só
/// representa o achado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardlinkDeSegredoDetectado {
    pub caminho: PathBuf,
}

/// Monta os avisos a partir dos caminhos que o adaptador já identificou
/// (nome casando um padrão de segredo, `nlink > 1`). Sem achado, vazio.
pub fn avisos_de_hardlink_de_segredo(
    caminhos_com_hardlink: &[PathBuf],
) -> Vec<HardlinkDeSegredoDetectado> {
    caminhos_com_hardlink
        .iter()
        .cloned()
        .map(|caminho| HardlinkDeSegredoDetectado { caminho })
        .collect()
}

/// A abertura exige confirmação explícita quando há algum achado e ele
/// ainda não foi confirmado pelo dev (decisão 1 do TSR 12.1: aviso, não
/// barreira — o R3 fica como limite declarado).
pub fn hardlink_de_segredo_exige_confirmacao(
    achados: &[HardlinkDeSegredoDetectado],
    confirmado: bool,
) -> bool {
    !achados.is_empty() && !confirmado
}

#[cfg(test)]
mod testes {
    use super::*;

    fn p(texto: &str) -> PathBuf {
        PathBuf::from(texto)
    }

    fn contexto() -> ContextoDaPasta {
        ContextoDaPasta {
            pasta: p("/trabalho/projeto"),
            home_do_usuario: p("/casa/dono"),
            dados_do_app: p("/dados"),
            pastas_sensiveis: vec![p("/casa/dono/.ssh"), p("/casa/dono/.gitconfig")],
            outros_projetos: vec![p("/trabalho/outro-projeto")],
            posicao_no_repositorio: PosicaoNoRepositorio::ForaDeRepositorio,
        }
    }

    #[test]
    fn pasta_valida_e_aceita() {
        assert_eq!(validar(&contexto()), Ok(()));
    }

    #[test]
    fn raiz_e_recusada() {
        let mut c = contexto();
        c.pasta = p("/");
        assert_eq!(validar(&c), Err(ErroDePasta::Raiz));
    }

    #[test]
    fn pasta_pessoal_do_usuario_e_recusada_igual_e_ancestral() {
        let mut c = contexto();
        c.pasta = p("/casa/dono");
        assert_eq!(validar(&c), Err(ErroDePasta::PastaPessoalDoUsuario));

        // Ancestral do HOME (ex.: todo o /casa): exporia o HOME inteiro.
        let mut c = contexto();
        c.pasta = p("/casa");
        assert_eq!(validar(&c), Err(ErroDePasta::PastaPessoalDoUsuario));

        // Descendente do HOME é o caso comum e deve ser aceito.
        let mut c = contexto();
        c.pasta = p("/casa/dono/projetos/x");
        assert_eq!(validar(&c), Ok(()));
    }

    #[test]
    fn sobreposicao_com_dados_do_app_e_recusada_nos_dois_sentidos() {
        let mut c = contexto();
        c.pasta = p("/dados/projetos/outro");
        assert_eq!(validar(&c), Err(ErroDePasta::SobreposicaoComDadosDoApp));

        let mut c = contexto();
        c.pasta = p("/dados");
        c.dados_do_app = p("/dados/sub");
        assert_eq!(validar(&c), Err(ErroDePasta::SobreposicaoComDadosDoApp));
    }

    #[test]
    fn pasta_sensivel_e_recusada_igual_ancestral_e_descendente() {
        let mut c = contexto();
        c.pasta = p("/casa/dono/.ssh");
        assert!(matches!(
            validar(&c),
            Err(ErroDePasta::SobreposicaoComPastaSensivel { .. })
        ));

        let mut c = contexto();
        c.pasta = p("/casa/dono/.ssh/dentro");
        assert!(matches!(
            validar(&c),
            Err(ErroDePasta::SobreposicaoComPastaSensivel { .. })
        ));
    }

    #[test]
    fn outro_projeto_e_recusado_igual_ancestral_e_descendente() {
        for pasta in [
            p("/trabalho/outro-projeto"),
            p("/trabalho"),
            p("/trabalho/outro-projeto/dentro"),
        ] {
            let mut c = contexto();
            c.pasta = pasta.clone();
            assert!(
                matches!(
                    validar(&c),
                    Err(ErroDePasta::SobreposicaoComOutroProjeto { .. })
                ),
                "{pasta:?}"
            );
        }
    }

    #[test]
    fn nome_de_pasta_que_so_comeca_igual_a_outro_projeto_e_aceito() {
        let mut c = contexto();
        c.pasta = p("/trabalho/outro-projeto-2");
        assert_eq!(validar(&c), Ok(()));
    }

    #[test]
    fn caractere_nao_suportado_e_recusado() {
        for c in ['"', '\\', '\n', '\r', '\0', '\u{1b}'] {
            let mut ctx = contexto();
            ctx.pasta = PathBuf::from(format!("/trabalho/pro{c}jeto"));
            assert_eq!(
                validar(&ctx),
                Err(ErroDePasta::CaractereNaoSuportado { caractere: c }),
                "{c:?}"
            );
        }
    }

    #[test]
    fn subpasta_de_repositorio_e_recusada_raiz_e_worktree_aceitos() {
        let mut c = contexto();
        c.posicao_no_repositorio = PosicaoNoRepositorio::Subpasta;
        assert_eq!(validar(&c), Err(ErroDePasta::SubpastaDeRepositorio));

        let mut c = contexto();
        c.posicao_no_repositorio = PosicaoNoRepositorio::Raiz;
        assert_eq!(validar(&c), Ok(()));

        let mut c = contexto();
        c.posicao_no_repositorio = PosicaoNoRepositorio::ForaDeRepositorio;
        assert_eq!(validar(&c), Ok(()));
    }

    // --- TSR 12.1, decisão 1: aviso de hardlink de segredo -----------------

    #[test]
    fn sem_achado_nao_exige_confirmacao() {
        let achados = avisos_de_hardlink_de_segredo(&[]);
        assert!(achados.is_empty());
        assert!(!hardlink_de_segredo_exige_confirmacao(&achados, false));
        assert!(!hardlink_de_segredo_exige_confirmacao(&achados, true));
    }

    #[test]
    fn achado_exige_confirmacao_ate_o_dev_confirmar() {
        let achados = avisos_de_hardlink_de_segredo(&[p("/trabalho/projeto/.env")]);
        assert_eq!(achados.len(), 1);
        assert_eq!(achados[0].caminho, p("/trabalho/projeto/.env"));
        assert!(hardlink_de_segredo_exige_confirmacao(&achados, false));
        assert!(!hardlink_de_segredo_exige_confirmacao(&achados, true));
    }

    #[test]
    fn primeiro_motivo_encontrado_e_devolvido_na_ordem_raiz_antes_de_tudo() {
        // Pasta é raiz E teria sobreposição com dados do app (dados = "/"):
        // a raiz vence, porque é checada primeiro.
        let mut c = contexto();
        c.pasta = p("/");
        c.dados_do_app = p("/");
        assert_eq!(validar(&c), Err(ErroDePasta::Raiz));
    }
}
