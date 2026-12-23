//! Armazenamento persistente do app em SQLite (TSR seção 7.9, SD-09).
//!
//! Banco único em `<dados>/estado.db` (`rusqlite`, decidido no TSR
//! 2026-11-17). A primeira tabela é `consumo_turnos (projeto_id,
//! dia_local, turnos)`, que implementa a porta
//! `squad_core::consumo::ArmazenamentoDeConsumo`: contagem de turnos por
//! projeto e por dia local, preservada entre reinícios do app (CA64,
//! CA35).
//!
//! O esquema é mínimo e extensível: a função [`BancoDeEstado::abrir`]
//! aplica migrações idempotentes pelo `PRAGMA user_version` (hoje só a
//! versão 1, a tabela de consumo). Tabelas novas de tarefas futuras entram
//! como degraus novos na mesma função.
//!
//! **Falha fecha** (invariante da seção 4 do TSR): qualquer erro ao abrir,
//! migrar, ler ou gravar devolve `ErroDeArmazenamento`, que o controlador
//! de consumo converte em `ErroDeConsumo::Armazenamento` — sem saber a
//! contagem, o turno não é enviado. Não existe "contar mesmo assim".

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension};

use squad_core::consumo::{ArmazenamentoDeConsumo, DiaLocal, ErroDeArmazenamento};
use squad_core::projeto::IdDeProjeto;

/// Nome fixo do banco dentro de `<dados>/` (TSR 7.9).
pub const NOME_DO_BANCO: &str = "estado.db";

/// Versão atual do esquema. Cada degrau da migração leva o banco de
/// `v` para `v + 1`; tarefas futuras acrescentam degraus aqui.
const VERSAO_DO_ESQUEMA: u32 = 1;

/// Erro de abertura ou migração do banco de estado. Sempre com texto
/// legível (CA1); a mesma porta `ErroDeArmazenamento` é usada para o
/// controlador não precisar de um segundo tipo de falha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroDeAbertura(pub String);

impl fmt::Display for ErroDeAbertura {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "banco de estado: {}", self.0)
    }
}

impl std::error::Error for ErroDeAbertura {}

fn erro_sql(contexto: &'static str) -> impl Fn(rusqlite::Error) -> ErroDeAbertura {
    move |e| ErroDeAbertura(format!("{contexto}: {e}"))
}

fn erro_armazenamento(contexto: &'static str) -> impl Fn(rusqlite::Error) -> ErroDeArmazenamento {
    move |e| ErroDeArmazenamento(format!("{contexto}: {e}"))
}

/// O banco de estado do app. Implementa
/// [`ArmazenamentoDeConsumo`] diretamente: a porta é dona única
/// (`&mut self` em `registrar_turno`), um `Connection` por processo é o
/// que o controlador usa, e o próprio SQLite serializa gravações se um dia
/// houver mais de uma conexão sobre o mesmo arquivo.
pub struct BancoDeEstado {
    conexao: Connection,
    caminho: PathBuf,
}

impl BancoDeEstado {
    /// Abre (e cria, se não existir) `<dados>/estado.db` e aplica as
    /// migrações pendentes. Qualquer falha — `<dados>` sem permissão,
    /// arquivo que não é um banco SQLite, disco cheio — devolve erro e
    /// nada é criado nem alterado parcialmente (a migração roda dentro de
    /// uma transação).
    pub fn abrir(dados_do_app: &Path) -> Result<Self, ErroDeAbertura> {
        fs::create_dir_all(dados_do_app).map_err(|e| {
            ErroDeAbertura(format!(
                "falha ao criar a pasta de dados {}: {e}",
                dados_do_app.display()
            ))
        })?;
        let caminho = dados_do_app.join(NOME_DO_BANCO);
        let conexao = Connection::open(&caminho).map_err(erro_sql("falha ao abrir o estado.db"))?;
        let banco = Self { conexao, caminho };
        banco.migrar()?;
        Ok(banco)
    }

    /// Caminho do arquivo aberto (para diagnóstico e testes).
    pub fn caminho(&self) -> &Path {
        &self.caminho
    }

    /// Leva o banco degrau a degrau até [`VERSAO_DO_ESQUEMA`], dentro de
    /// uma transação única: um banco interrompido no meio não fica com
    /// metade de uma versão aplicada.
    fn migrar(&self) -> Result<(), ErroDeAbertura> {
        let versao: u32 = self
            .conexao
            .pragma_query_value(None, "user_version", |linha| linha.get(0))
            .map_err(erro_sql("falha ao ler a versão do esquema"))?;
        if versao >= VERSAO_DO_ESQUEMA {
            return Ok(());
        }
        let transacao = self
            .conexao
            .unchecked_transaction()
            .map_err(erro_sql("falha ao iniciar a migração"))?;
        // Degrau 0 → 1: a tabela de consumo da SD-09.
        transacao
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS consumo_turnos (
                    projeto_id TEXT NOT NULL,
                    dia_local  TEXT NOT NULL,
                    turnos     INTEGER NOT NULL DEFAULT 0,
                    PRIMARY KEY (projeto_id, dia_local)
                );",
            )
            .map_err(erro_sql("falha ao criar a tabela consumo_turnos"))?;
        transacao
            .pragma_update(None, "user_version", VERSAO_DO_ESQUEMA)
            .map_err(erro_sql("falha ao marcar a versão do esquema"))?;
        transacao
            .commit()
            .map_err(erro_sql("falha ao concluir a migração"))
    }
}

/// O dia local vai ao banco como texto `AAAA-MM-DD` (o `Display` de
/// `DiaLocal`): legível, ordenável lexicograficamente e sem depender de
/// fuso na leitura.
fn chave_do_dia(dia: DiaLocal) -> String {
    dia.to_string()
}

impl ArmazenamentoDeConsumo for BancoDeEstado {
    fn turnos_do_dia(
        &self,
        projeto: &IdDeProjeto,
        dia: DiaLocal,
    ) -> Result<u32, ErroDeArmazenamento> {
        let turnos: Option<i64> = self
            .conexao
            .query_row(
                "SELECT turnos FROM consumo_turnos
                 WHERE projeto_id = ?1 AND dia_local = ?2",
                rusqlite::params![projeto.como_str(), chave_do_dia(dia)],
                |linha| linha.get(0),
            )
            .optional()
            .map_err(erro_armazenamento("falha ao ler a contagem de turnos"))?;
        match turnos {
            Some(valor) => u32::try_from(valor)
                .map_err(|_| ErroDeArmazenamento(format!("contagem fora da faixa: {valor}"))),
            None => Ok(0),
        }
    }

    /// Soma um turno na linha `(projeto, dia)` de forma atômica: a mesma
    /// instrução cria a linha ou incrementa a existente e já devolve o
    /// total. A virada do dia local zera a contagem pela própria chave —
    /// nenhuma limpeza é necessária.
    fn registrar_turno(
        &mut self,
        projeto: &IdDeProjeto,
        dia: DiaLocal,
    ) -> Result<u32, ErroDeArmazenamento> {
        let total: i64 = self
            .conexao
            .query_row(
                "INSERT INTO consumo_turnos (projeto_id, dia_local, turnos)
                 VALUES (?1, ?2, 1)
                 ON CONFLICT (projeto_id, dia_local)
                 DO UPDATE SET turnos = turnos + 1
                 RETURNING turnos",
                rusqlite::params![projeto.como_str(), chave_do_dia(dia)],
                |linha| linha.get(0),
            )
            .map_err(erro_armazenamento("falha ao registrar o turno"))?;
        u32::try_from(total)
            .map_err(|_| ErroDeArmazenamento(format!("contagem fora da faixa: {total}")))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta_temporaria(nome: &str) -> PathBuf {
        let base = std::env::temp_dir();
        base.join(format!(
            "squad-adapters-estado-db-{nome}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ))
    }

    fn dia(ano: i32, mes: u8, d: u8) -> DiaLocal {
        DiaLocal::novo(ano, mes, d).expect("dia válido")
    }

    #[test]
    fn cria_o_banco_e_a_tabela_em_dados_novo() {
        let pasta = pasta_temporaria("criacao");
        let banco = BancoDeEstado::abrir(&pasta).expect("abre");
        assert!(banco.caminho().ends_with("estado.db"));
        assert!(banco.caminho().exists());
        // Abrir de novo é idempotente: tabela já existe, migração não
        // repete.
        drop(banco);
        let de_novo = BancoDeEstado::abrir(&pasta).expect("reabre");
        let versao: u32 = de_novo
            .conexao
            .pragma_query_value(None, "user_version", |l| l.get(0))
            .expect("lê user_version");
        assert_eq!(versao, VERSAO_DO_ESQUEMA);
        let _ = fs::remove_dir_all(&pasta);
    }

    // CA64: a contagem sobrevive ao fechamento do banco — é o "reinício
    // preserva a contagem" do plano de testes.
    #[test]
    fn contagem_persiste_entre_instancias_do_banco() {
        let pasta = pasta_temporaria("persistencia");
        let projeto = IdDeProjeto::novo("p1");
        let hoje = dia(2026, 12, 22);
        {
            let mut banco = BancoDeEstado::abrir(&pasta).expect("abre");
            assert_eq!(banco.registrar_turno(&projeto, hoje), Ok(1));
            assert_eq!(banco.registrar_turno(&projeto, hoje), Ok(2));
        }
        let banco = BancoDeEstado::abrir(&pasta).expect("reabre");
        assert_eq!(banco.turnos_do_dia(&projeto, hoje), Ok(2));
        let _ = fs::remove_dir_all(&pasta);
    }

    // CA64: a virada do dia local zera pela própria chave
    // (projeto_id, dia_local), sem apagar a contagem do dia anterior.
    #[test]
    fn virada_do_dia_local_zera_a_contagem() {
        let pasta = pasta_temporaria("virada");
        let mut banco = BancoDeEstado::abrir(&pasta).expect("abre");
        let projeto = IdDeProjeto::novo("p1");
        let hoje = dia(2026, 12, 31);
        let amanha = dia(2027, 1, 1);
        banco.registrar_turno(&projeto, hoje).expect("t1");
        banco.registrar_turno(&projeto, hoje).expect("t2");
        assert_eq!(banco.turnos_do_dia(&projeto, amanha), Ok(0));
        assert_eq!(banco.registrar_turno(&projeto, amanha), Ok(1));
        // O dia anterior continua guardado.
        assert_eq!(banco.turnos_do_dia(&projeto, hoje), Ok(2));
        let _ = fs::remove_dir_all(&pasta);
    }

    #[test]
    fn projetos_tem_contagens_independentes() {
        let pasta = pasta_temporaria("projetos");
        let mut banco = BancoDeEstado::abrir(&pasta).expect("abre");
        let a = IdDeProjeto::novo("projeto-a");
        let b = IdDeProjeto::novo("projeto-b");
        let hoje = dia(2026, 12, 22);
        banco.registrar_turno(&a, hoje).expect("a1");
        banco.registrar_turno(&a, hoje).expect("a2");
        banco.registrar_turno(&b, hoje).expect("b1");
        assert_eq!(banco.turnos_do_dia(&a, hoje), Ok(2));
        assert_eq!(banco.turnos_do_dia(&b, hoje), Ok(1));
        let _ = fs::remove_dir_all(&pasta);
    }

    // Falha fecha: um arquivo que não é um banco SQLite faz a abertura
    // falhar, em vez de sobrescrever ou fingir contagem zero.
    #[test]
    fn arquivo_corrompido_fecha_com_erro() {
        let pasta = pasta_temporaria("corrompido");
        fs::create_dir_all(&pasta).expect("cria pasta");
        fs::write(pasta.join(NOME_DO_BANCO), b"isso nao e um sqlite").expect("escreve lixo");
        assert!(BancoDeEstado::abrir(&pasta).is_err());
        let _ = fs::remove_dir_all(&pasta);
    }

    // Falha fecha: `estado.db` ocupado por um diretório (impossível abrir)
    // devolve erro.
    #[test]
    fn estado_db_como_diretorio_fecha_com_erro() {
        let pasta = pasta_temporaria("diretorio");
        fs::create_dir_all(pasta.join(NOME_DO_BANCO)).expect("cria dir no lugar do banco");
        assert!(BancoDeEstado::abrir(&pasta).is_err());
        let _ = fs::remove_dir_all(&pasta);
    }

    // A porta é `Send` (uma thread pode possuir o armazenamento de cada
    // vez); prova em tempo de compilação.
    #[test]
    fn banco_de_estado_e_send() {
        fn e_send<T: Send>() {}
        e_send::<BancoDeEstado>();
    }
}
