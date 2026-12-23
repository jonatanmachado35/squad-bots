//! Transporte JSON-RPC 2.0 sobre stdio do filho (TSR 7.1).
//!
//! Uma mensagem JSON por linha, uma thread leitora e uma escritora, sem
//! runtime assíncrono (T-2). O enquadramento fecha a sessão quando o
//! canal não é confiável:
//!
//! - linha acima de [`LINHA_MAXIMA`] (8 MiB);
//! - [`TETO_DE_LINHAS_INVALIDAS`] linhas que não são JSON em sequência;
//! - fim inesperado do stdout.
//!
//! Os três casos chamam [`ManipuladorDeLinhas::ao_falhar`], que o cliente
//! traduz para `FalhaDeInfraestrutura { origem: Harness }` — e todas as
//! esperas pendentes acordam com erro, sem travamento (CA12).
//!
//! O `stderr` do harness fica num anel de memória de
//! [`CAPACIDADE_DO_STDERR`] (64 KiB), nunca em disco; o cliente filtra
//! segredos ao lê-lo. Nenhum registro de protocolo é escrito.

use std::collections::{HashMap, VecDeque};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::Value;

use squad_core::segredo::Segredo;

use super::filho::Canais;
use super::mensagens;

/// Teto de uma linha do protocolo (TSR 7.1): 8 MiB **contando o `\n`**.
/// Interpretação adotada (TSR diz "linha acima de 8 MiB"): a linha é o
/// que vai no fio, então o `\n` final entra na conta — o conteúdo JSON
/// máximo aceito é `LINHA_MAXIMA - 1` bytes. Testado na borda exata.
pub const LINHA_MAXIMA: usize = 8 * 1024 * 1024;

/// Linhas não-JSON seguidas que fecham a sessão (TSR 7.1).
pub const TETO_DE_LINHAS_INVALIDAS: u32 = 3;

/// Capacidade do anel de `stderr` em memória (TSR 7.1): 64 KiB.
pub const CAPACIDADE_DO_STDERR: usize = 64 * 1024;

fn travar<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Uma linha a escrever no stdin do filho.
pub enum Escrita {
    /// Linha já serializada.
    Linha(Vec<u8>),
    /// Linha montada **a partir do `Segredo` direto no buffer do
    /// escritor** (TSR 7.1): `antes` e `depois` são os pedaços da linha
    /// já serializados; o valor do segredo entra entre eles escapado para
    /// JSON, sem virar `serde_json::Value`, `String` de mensagem nem
    /// aparecer em qualquer registro (condição 2 da decisão 008, CA60).
    ///
    /// O segredo vai em `Arc`: o cliente guarda a **mesma** instância
    /// para filtrá-la do anel de `stderr`, então não existe nenhuma
    /// cópia em claro da chave na sessão — o `Arc` daqui morre com a
    /// escrita, o do cliente morre com ele.
    ComSegredo {
        antes: Vec<u8>,
        segredo: Arc<Segredo>,
        depois: Vec<u8>,
    },
}

/// Anel de bytes em memória para o `stderr` do harness.
///
/// Guarda só os últimos `capacidade` bytes: `stderr` não é protocolo e
/// pode ser longo; o que interessa em caso de falha é o final.
pub struct AnelDeBytes {
    dados: VecDeque<u8>,
    capacidade: usize,
}

impl AnelDeBytes {
    pub fn novo(capacidade: usize) -> Self {
        Self {
            dados: VecDeque::new(),
            capacidade,
        }
    }

    pub fn empurrar(&mut self, dados: &[u8]) {
        self.dados.extend(dados.iter().copied());
        while self.dados.len() > self.capacidade {
            self.dados.pop_front();
        }
    }

    /// O conteúdo como texto (lossy). A filtragem de segredos é de quem
    /// lê — o anel não sabe o que é segredo.
    pub fn texto(&self) -> String {
        let bytes: Vec<u8> = self.dados.iter().copied().collect();
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

/// Espera registrada por uma resposta do harness.
pub enum Pendente {
    /// A resposta volta por este canal (pedidos síncronos do cliente).
    Resposta(Sender<Result<Value, Value>>),
    /// A resposta vira um evento (o `session/prompt`, cujo resultado
    /// fecha o turno). Recebe a mensagem inteira.
    Evento(Box<dyn FnOnce(&Value) + Send>),
}

/// O que a thread leitora faz com as linhas que não são resposta.
pub trait ManipuladorDeLinhas: Send + Sync + 'static {
    /// Pedido do harness ao cliente (tem `id` e `method`).
    fn ao_pedido_do_harness(&self, mensagem: &Value);
    /// Notificação do harness (tem `method`, sem `id`).
    fn a_notificacao(&self, mensagem: &Value);
    /// O enquadramento quebrou, a escrita falhou ou o stdout acabou sem
    /// encerramento pedido. Chamado uma única vez.
    fn ao_falhar(&self, detalhe: String);
}

struct Interno {
    pendentes: Mutex<HashMap<String, Pendente>>,
    falha: Mutex<Option<String>>,
    encerrando: AtomicBool,
}

enum Leitura {
    Linha(Vec<u8>),
    Fim,
    Gigante,
}

/// Lê uma linha respeitando [`LINHA_MAXIMA`]: para de acumular assim que
/// o limite passa (sem esperar um `\n` que pode nunca chegar).
fn ler_linha(leitor: &mut BufReader<Box<dyn Read + Send>>) -> io::Result<Leitura> {
    let mut linha = Vec::new();
    loop {
        let lida = {
            let disponivel = leitor.fill_buf()?;
            if disponivel.is_empty() {
                return Ok(if linha.is_empty() {
                    Leitura::Fim
                } else {
                    Leitura::Linha(linha)
                });
            }
            let ate = disponivel
                .iter()
                .position(|b| *b == b'\n')
                .map_or(disponivel.len(), |p| p + 1);
            linha.extend_from_slice(&disponivel[..ate]);
            ate
        };
        leitor.consume(lida);
        if linha.len() > LINHA_MAXIMA {
            return Ok(Leitura::Gigante);
        }
        if linha.last() == Some(&b'\n') {
            return Ok(Leitura::Linha(linha));
        }
    }
}

fn despachar(mensagem: &Value, interno: &Arc<Interno>, manipulador: &Arc<dyn ManipuladorDeLinhas>) {
    if mensagens::e_resposta(mensagem) {
        let id = mensagens::id_como_texto(mensagem).unwrap_or_default();
        let pendente = travar(&interno.pendentes).remove(&id);
        match pendente {
            Some(Pendente::Resposta(tx)) => {
                let resultado = if let Some(erro) = mensagem.get("error") {
                    Err(erro.clone())
                } else {
                    Ok(mensagem.get("result").cloned().unwrap_or(Value::Null))
                };
                let _ = tx.send(resultado);
            }
            Some(Pendente::Evento(f)) => f(mensagem),
            None => {}
        }
        return;
    }
    if mensagens::e_pedido_do_harness(mensagem) {
        manipulador.ao_pedido_do_harness(mensagem);
        return;
    }
    if mensagens::metodo(mensagem).is_some() {
        manipulador.a_notificacao(mensagem);
    }
    // JSON válido sem `method` e sem `id` conhecido: fora do protocolo,
    // mas não é "JSON inválido" — ignorado, sem contar no teto.
}

fn falhar(interno: &Arc<Interno>, manipulador: &Arc<dyn ManipuladorDeLinhas>, detalhe: String) {
    {
        let mut falha = travar(&interno.falha);
        if falha.is_some() {
            return; // primeira falha vence; as demais são eco da mesma queda
        }
        *falha = Some(detalhe.clone());
    }
    // Toda espera acorda com erro: nada fica pendurado (CA12).
    let pendentes = std::mem::take(&mut *travar(&interno.pendentes));
    for (_, pendente) in pendentes {
        if let Pendente::Resposta(tx) = pendente {
            let _ = tx.send(Err(Value::String(detalhe.clone())));
        }
    }
    manipulador.ao_falhar(detalhe);
}

fn leitor(
    saida: Box<dyn Read + Send>,
    interno: Arc<Interno>,
    manipulador: Arc<dyn ManipuladorDeLinhas>,
) {
    let mut leitor = BufReader::with_capacity(64 * 1024, saida);
    let mut invalidas = 0u32;
    loop {
        match ler_linha(&mut leitor) {
            Ok(Leitura::Linha(linha)) => {
                let texto = String::from_utf8_lossy(&linha);
                if texto.trim().is_empty() {
                    continue;
                }
                match serde_json::from_str::<Value>(&texto) {
                    Ok(mensagem) => {
                        invalidas = 0;
                        despachar(&mensagem, &interno, &manipulador);
                    }
                    Err(_) => {
                        invalidas += 1;
                        if invalidas >= TETO_DE_LINHAS_INVALIDAS {
                            falhar(
                                &interno,
                                &manipulador,
                                format!(
                                    "{TETO_DE_LINHAS_INVALIDAS} linhas seguidas que não são JSON no stdout do harness"
                                ),
                            );
                            return;
                        }
                    }
                }
            }
            Ok(Leitura::Gigante) => {
                falhar(
                    &interno,
                    &manipulador,
                    "o harness mandou uma linha acima de 8 MiB".to_string(),
                );
                return;
            }
            Ok(Leitura::Fim) => {
                if !interno.encerrando.load(Ordering::Acquire) {
                    falhar(
                        &interno,
                        &manipulador,
                        "o stdout do harness fechou de forma inesperada".to_string(),
                    );
                }
                return;
            }
            Err(e) => {
                if !interno.encerrando.load(Ordering::Acquire) {
                    falhar(
                        &interno,
                        &manipulador,
                        format!("falha ao ler o stdout do harness: {e}"),
                    );
                }
                return;
            }
        }
    }
}

fn escritor(
    mut entrada: Box<dyn Write + Send>,
    rx: Receiver<Escrita>,
    interno: Arc<Interno>,
    manipulador: Arc<dyn ManipuladorDeLinhas>,
) {
    for escrita in rx {
        let resultado = match escrita {
            Escrita::Linha(mut linha) => {
                linha.push(b'\n');
                entrada.write_all(&linha).and_then(|_| entrada.flush())
            }
            Escrita::ComSegredo {
                antes,
                segredo,
                depois,
            } => {
                // A linha é montada aqui, no buffer do escritor: o segredo
                // nunca foi `serde_json::Value` nem texto de mensagem
                // (contrato do TSR 7.1; condição 2 da decisão 008).
                let mut linha = antes;
                mensagens::escapar_json_no_buffer(segredo.expor(), &mut linha);
                linha.extend_from_slice(&depois);
                linha.push(b'\n');
                let resultado = entrada.write_all(&linha).and_then(|_| entrada.flush());
                // O buffer carregou a chave em claro: zera no drop como o
                // próprio `Segredo` faz (melhor esforço, mesmo padrão).
                linha.fill(0);
                std::hint::black_box(&linha);
                resultado
            }
        };
        if let Err(e) = resultado {
            let detalhe = format!("falha ao escrever no stdin do harness: {e}");
            if interno.encerrando.load(Ordering::Acquire) {
                // Durante o encerramento pedido a escrita morta é eco da
                // queda, não falha nova: só registra, sem acordar ninguém.
                let mut falha = travar(&interno.falha);
                if falha.is_none() {
                    *falha = Some(detalhe);
                }
            } else {
                // Mesmo caminho do leitor: toda espera acorda com erro e
                // o controlador recebe `FalhaDeInfraestrutura` — o turno
                // não fica mudo até a inatividade (CA12).
                falhar(&interno, &manipulador, detalhe);
            }
            return;
        }
    }
}

fn leitor_de_erro(mut erro: Box<dyn Read + Send>, anel: Arc<Mutex<AnelDeBytes>>) {
    let mut buf = [0u8; 8192];
    loop {
        match erro.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => travar(&anel).empurrar(&buf[..n]),
        }
    }
}

/// As três threads e o estado compartilhado do canal.
pub struct Transporte {
    escritor: Sender<Escrita>,
    interno: Arc<Interno>,
    fios: Vec<JoinHandle<()>>,
}

impl Transporte {
    /// Sobe as três threads sobre os canais do filho.
    pub fn iniciar(
        canais: Canais,
        manipulador: Arc<dyn ManipuladorDeLinhas>,
        stderr: Arc<Mutex<AnelDeBytes>>,
    ) -> io::Result<Self> {
        let interno = Arc::new(Interno {
            pendentes: Mutex::new(HashMap::new()),
            falha: Mutex::new(None),
            encerrando: AtomicBool::new(false),
        });
        let (tx, rx) = channel::<Escrita>();

        let fio_escritor = thread::Builder::new()
            .name("squad-acp-escritor".to_string())
            .spawn({
                let interno = Arc::clone(&interno);
                let manipulador = Arc::clone(&manipulador);
                move || escritor(canais.entrada, rx, interno, manipulador)
            })?;
        let fio_leitor = thread::Builder::new()
            .name("squad-acp-leitor".to_string())
            .spawn({
                let interno = Arc::clone(&interno);
                move || leitor(canais.saida, interno, manipulador)
            })?;
        let fio_stderr = thread::Builder::new()
            .name("squad-acp-stderr".to_string())
            .spawn(move || leitor_de_erro(canais.erro, stderr))?;

        Ok(Self {
            escritor: tx,
            interno,
            fios: vec![fio_escritor, fio_leitor, fio_stderr],
        })
    }

    /// O canal de escrita (o núcleo do cliente também o guarda, para
    /// responder pedidos do harness de dentro da thread leitora).
    pub fn escritor(&self) -> Sender<Escrita> {
        self.escritor.clone()
    }

    pub fn registrar_pendente(&self, id: String, pendente: Pendente) {
        travar(&self.interno.pendentes).insert(id, pendente);
    }

    /// O canal está quebrado (enquadramento, escrita ou fim inesperado)?
    pub fn falhou(&self) -> bool {
        travar(&self.interno.falha).is_some()
    }

    /// Detalhe da primeira falha, se houve.
    pub fn detalhe_da_falha(&self) -> Option<String> {
        travar(&self.interno.falha).clone()
    }

    /// Marca o encerramento proposital: o fim do stdout passa a ser
    /// esperado e não vira `FalhaDoHarness`.
    pub fn marcar_encerramento(&self) {
        self.interno.encerrando.store(true, Ordering::Release);
    }

    /// Espera as threads leitoras terminarem (depois de o filho morrer).
    /// A escritora pode ficar presa num clone vivo do canal — por isso
    /// não é esperada aqui; ela sai sozinha ao falhar a escrita.
    pub fn terminar(mut self) {
        for fio in self.fios.drain(..).skip(1) {
            let _ = fio.join();
        }
    }
}

/// Espera por uma resposta com prazo, usada pelos pedidos síncronos.
pub fn esperar_resposta(
    rx: &Receiver<Result<Value, Value>>,
    prazo: Duration,
) -> Result<Result<Value, Value>, String> {
    match rx.recv_timeout(prazo) {
        Ok(r) => Ok(r),
        Err(_) => Err(format!("o harness não respondeu em {} s", prazo.as_secs())),
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::sync::atomic::AtomicU64;

    /// Entrada que sempre falha: o stdin morto do harness (BUG-01).
    struct EntradaMorta;

    impl Write for EntradaMorta {
        fn write(&mut self, _b: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "stdin morto"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "stdin morto"))
        }
    }

    /// Saída que fica muda até o teste largar o fio (o stdout vivo do
    /// harness).
    struct SaidaPresa(Receiver<()>);

    impl Read for SaidaPresa {
        fn read(&mut self, _b: &mut [u8]) -> io::Result<usize> {
            let _ = self.0.recv();
            Ok(0)
        }
    }

    struct ManipuladorFalso {
        falhas: AtomicU64,
        aviso: Sender<()>,
    }

    impl ManipuladorDeLinhas for ManipuladorFalso {
        fn ao_pedido_do_harness(&self, _mensagem: &Value) {}
        fn a_notificacao(&self, _mensagem: &Value) {}
        fn ao_falhar(&self, _detalhe: String) {
            self.falhas.fetch_add(1, Ordering::Relaxed);
            let _ = self.aviso.send(());
        }
    }

    /// BUG-01 (QA, rodada 1): a escrita falha — o harness fechou o
    /// próprio stdin e segue vivo, com o stdout aberto. Antes a
    /// escritora só marcava a falha e a espera ficava muda até a
    /// inatividade de 15 min. Agora toda espera acorda com erro e
    /// `ao_falhar` é chamado uma única vez — sem deadlock e sem evento
    /// duplicado quando o stdout fecha em seguida.
    #[test]
    fn falha_de_escrita_acorda_as_esperas_e_avisa_uma_vez() {
        let (aviso_tx, aviso_rx) = channel();
        let manipulador = Arc::new(ManipuladorFalso {
            falhas: AtomicU64::new(0),
            aviso: aviso_tx,
        });
        let (guarda_saida, solta_saida) = channel();
        let canais = Canais {
            entrada: Box::new(EntradaMorta),
            saida: Box::new(SaidaPresa(solta_saida)),
            erro: Box::new(io::empty()),
        };
        let transporte = Transporte::iniciar(
            canais,
            manipulador.clone(),
            Arc::new(Mutex::new(AnelDeBytes::novo(CAPACIDADE_DO_STDERR))),
        )
        .expect("o transporte sobe");

        // A espera do turno fica registrada; a linha nunca chega.
        let (tx, rx) = channel();
        transporte.registrar_pendente("1".to_string(), Pendente::Resposta(tx));
        transporte
            .escritor()
            .send(Escrita::Linha(br#"{"jsonrpc":"2.0"}"#.to_vec()))
            .expect("a fila aceita a escrita");

        // A espera acorda com erro, sem esperar a inatividade.
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Err(_)) => {}
            outro => panic!("a espera devia acordar com erro, veio {outro:?}"),
        }
        // E o controlador é avisado (`FalhaDeInfraestrutura`).
        aviso_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("ao_falhar não foi chamado");
        assert!(transporte.falhou());
        assert!(
            transporte
                .detalhe_da_falha()
                .is_some_and(|d| d.contains("escrever")),
            "detalhe: {:?}",
            transporte.detalhe_da_falha()
        );

        // O stdout fecha depois: é eco da mesma queda, sem evento
        // duplicado.
        drop(guarda_saida);
        thread::sleep(Duration::from_millis(200));
        assert_eq!(manipulador.falhas.load(Ordering::Relaxed), 1);

        transporte.marcar_encerramento();
        transporte.terminar();
    }

    /// A borda exata do teto de linha: a contagem inclui o `\n` (ver a
    /// doc de [`LINHA_MAXIMA`]). Conteúdo de 8 MiB - 1 seguido de `\n`
    /// passa; um byte a mais vira `Gigante`.
    #[test]
    fn teto_de_linha_na_borda_exata() {
        fn leitor_de(conteudo: usize) -> BufReader<Box<dyn Read + Send>> {
            let mut dados = vec![b'x'; conteudo];
            dados.push(b'\n');
            BufReader::new(Box::new(io::Cursor::new(dados)) as Box<dyn Read + Send>)
        }
        let mut ok = leitor_de(LINHA_MAXIMA - 1);
        match ler_linha(&mut ok).expect("a linha lê") {
            Leitura::Linha(linha) => assert_eq!(linha.len(), LINHA_MAXIMA),
            _ => panic!("8 MiB contando o \\n devia passar"),
        }
        let mut grande = leitor_de(LINHA_MAXIMA);
        assert!(matches!(
            ler_linha(&mut grande).expect("a linha lê"),
            Leitura::Gigante
        ));
    }
}
