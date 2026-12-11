//! AM: arquivo do perfil, validação de carga e erro distinto
//! `PerfilRecusado` (TSR 7.4; critério 2 da SD-03).
#![cfg(target_os = "macos")]
// Arquivo de teste de integração: `expect` e `panic` são o jeito de um teste
// falhar com mensagem, inclusive nas funções de apoio (o `clippy.toml` só
// libera dentro de `#[test]`).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

mod comum;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

use comum::{Cenario, afirmar_negado, afirmar_ok, sonda1, texto};
use squad_adapters::isolamento::seatbelt::execucao::{ErroDeExecucao, PerfilEmDisco};
use squad_adapters::isolamento::seatbelt::gerador::{PerfilGerado, RedeDoPerfil, gerar};

fn com_texto(texto: String) -> PerfilGerado {
    PerfilGerado {
        texto,
        marcador_de_medicao: None,
    }
}

#[test]
fn perfil_gerado_valido_carrega() {
    let c = Cenario::novo();
    let gerado = gerar(&c.entrada(RedeDoPerfil::SoProxy { porta: 18443 })).expect("gerar");
    let disco = PerfilEmDisco::escrever(&c.sessao, &gerado).expect("escrever");
    assert!(disco.validar_carga().is_ok());
}

#[test]
fn arquivo_do_perfil_tem_permissao_600_fica_em_sessoes_e_some_ao_encerrar() {
    let c = Cenario::novo();
    let gerado = gerar(&c.entrada(RedeDoPerfil::SoProxy { porta: 18443 })).expect("gerar");
    let disco = PerfilEmDisco::escrever(&c.sessao, &gerado).expect("escrever");
    let caminho = disco.caminho().to_path_buf();
    assert_eq!(caminho, c.sessao.join("perfil.sb"));
    let modo = fs::metadata(&caminho)
        .expect("metadados")
        .permissions()
        .mode();
    assert_eq!(modo & 0o777, 0o600, "permissão {modo:o}");
    let modo_dir = fs::metadata(&c.sessao).expect("pasta").permissions().mode();
    assert_eq!(modo_dir & 0o777, 0o700, "permissão da pasta {modo_dir:o}");
    assert_eq!(fs::read_to_string(&caminho).expect("ler"), gerado.texto);

    disco.encerrar().expect("encerrar");
    assert!(!caminho.exists(), "o perfil devia ter sido apagado");
}

#[test]
fn descartar_o_perfil_tambem_apaga_o_arquivo() {
    let c = Cenario::novo();
    let gerado = gerar(&c.entrada(RedeDoPerfil::SoProxy { porta: 18443 })).expect("gerar");
    let caminho = {
        let disco = PerfilEmDisco::escrever(&c.sessao, &gerado).expect("escrever");
        disco.caminho().to_path_buf()
    };
    assert!(!caminho.exists());
}

#[test]
fn perfil_antigo_e_substituido_e_link_plantado_nao_redireciona_a_escrita() {
    let c = Cenario::novo();
    fs::create_dir_all(&c.sessao).expect("pasta da sessão");
    let alvo = c.fora.join("alvo.txt");
    fs::write(&alvo, "original").expect("alvo");
    symlink(&alvo, c.sessao.join("perfil.sb")).expect("link plantado");

    let gerado = gerar(&c.entrada(RedeDoPerfil::SoProxy { porta: 18443 })).expect("gerar");
    let disco = PerfilEmDisco::escrever(&c.sessao, &gerado).expect("escrever");
    assert_eq!(fs::read_to_string(&alvo).expect("alvo"), "original");
    assert_eq!(
        fs::read_to_string(disco.caminho()).expect("perfil"),
        gerado.texto
    );
    assert!(
        !fs::symlink_metadata(disco.caminho())
            .expect("meta")
            .file_type()
            .is_symlink()
    );
}

#[test]
fn perfil_com_ip_literal_e_recusado_na_carga_com_erro_distinto() {
    let c = Cenario::novo();
    let gerado = gerar(&c.entrada(RedeDoPerfil::SoProxy { porta: 18443 })).expect("gerar");
    // O gerador nunca produz IP literal; aqui o texto é adulterado de
    // propósito para provar que a carga o recusa.
    let adulterado = com_texto(format!(
        "{}(allow network-outbound (remote tcp \"203.0.113.9:443\"))\n",
        gerado.texto
    ));
    let disco = PerfilEmDisco::escrever(&c.sessao, &adulterado).expect("escrever");
    match disco.validar_carga() {
        Err(ErroDeExecucao::PerfilRecusado { mensagem }) => {
            assert!(
                mensagem.contains("localhost"),
                "a mensagem devia explicar o motivo: {mensagem}"
            );
        }
        outro => panic!("devia ser PerfilRecusado, foi {outro:?}"),
    }
}

#[test]
fn perfil_com_erro_de_sintaxe_e_porta_invalida_tambem_sao_recusados() {
    let c = Cenario::novo();
    for ruim in [
        "(version 1)\n(deny default\n",
        "(version 1)\n(allow network-outbound (remote tcp \"localhost:0\"))\n",
        "(version 1)\n(allow network-outbound (remote tcp \"127.0.0.1:80\"))\n",
        "(version 1)\n(regra-que-nao-existe)\n",
    ] {
        let disco =
            PerfilEmDisco::escrever(&c.sessao, &com_texto(ruim.to_string())).expect("escrever");
        assert!(
            matches!(
                disco.validar_carga(),
                Err(ErroDeExecucao::PerfilRecusado { .. })
            ),
            "{ruim}"
        );
    }
}

#[test]
fn perfil_que_carrega_mas_nao_roda_a_prova_nao_e_perfil_recusado() {
    let c = Cenario::novo();
    // Carrega bem, mas não libera nem a execução: o comando de prova não
    // roda. É outro erro, distinto de `PerfilRecusado`.
    let disco = PerfilEmDisco::escrever(
        &c.sessao,
        &com_texto("(version 1)\n(deny default)\n".into()),
    )
    .expect("escrever");
    assert!(matches!(
        disco.validar_carga(),
        Err(ErroDeExecucao::ProvaDeCargaFalhou { .. })
    ));
}

#[test]
fn o_proprio_perfil_nao_e_alcancavel_pelo_processo_isolado() {
    let c = Cenario::novo();
    let perfil = c.perfil(&c.entrada(RedeDoPerfil::SoProxy { porta: 18443 }));
    let arquivo = texto(perfil.caminho()).to_string();
    // Controle: a sonda roda e enxerga a própria pasta.
    afirmar_ok(&sonda1(&perfil, &c.pasta, &["listar", texto(&c.pasta)]));
    afirmar_negado(&sonda1(&perfil, &c.pasta, &["ler", &arquivo]));
    afirmar_negado(&sonda1(&perfil, &c.pasta, &["escrever", &arquivo]));
    afirmar_negado(&sonda1(&perfil, &c.pasta, &["apagar", &arquivo]));
    assert!(perfil.caminho().exists());
}
