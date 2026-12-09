// Spike S-PUSH: proxy local HTTP CONNECT com lista de domínios permitidos.
// Não decripta nada: só decide pelo host do CONNECT e repassa os bytes (o TLS passa intacto).
// Registra toda tentativa (permitida ou bloqueada) num arquivo JSONL, que é como medimos
// quais domínios cada harness precisa (item 8 do S-PUSH).
//
// Uso: node proxy-dominios.mjs <porta> <arquivo-de-registro> [dominio ...]
//   Domínio "x.com" libera x.com e qualquer subdomínio de x.com. Sem domínios, bloqueia tudo.
//   Pedido HTTP comum (sem CONNECT) é sempre recusado: só túnel para a porta 443.

import http from 'node:http';
import net from 'node:net';
import fs from 'node:fs';

const [, , portaTxt, registro, ...dominios] = process.argv;
const porta = Number(portaTxt);
if (!porta || !registro) { console.error('uso: node proxy-dominios.mjs <porta> <registro> [dominio ...]'); process.exit(2); }
const permitidos = dominios.map(d => d.toLowerCase());

function permitido(host) {
  const h = host.toLowerCase();
  return permitidos.some(d => h === d || h.endsWith('.' + d));
}
function anotar(ev) { fs.appendFileSync(registro, JSON.stringify({ t: new Date().toISOString(), ...ev }) + '\n'); }

const servidor = http.createServer((req, res) => {
  anotar({ tipo: 'http', alvo: req.url, decisao: 'bloqueado' });
  res.writeHead(403); res.end('somente CONNECT\n');
});

servidor.on('connect', (req, cliente, cabeca) => {
  const [host, portaAlvoTxt] = String(req.url).split(':');
  const portaAlvo = Number(portaAlvoTxt || 443);
  const ok = permitido(host) && portaAlvo === 443;
  anotar({ tipo: 'connect', host, porta: portaAlvo, decisao: ok ? 'permitido' : 'bloqueado' });
  if (!ok) { cliente.end('HTTP/1.1 403 Forbidden\r\n\r\n'); return; }
  const destino = net.connect(portaAlvo, host, () => {
    cliente.write('HTTP/1.1 200 Connection Established\r\n\r\n');
    if (cabeca?.length) destino.write(cabeca);
    destino.pipe(cliente); cliente.pipe(destino);
  });
  destino.on('error', () => cliente.destroy());
  cliente.on('error', () => destino.destroy());
});

servidor.listen(porta, '127.0.0.1', () => console.log(`proxy em 127.0.0.1:${porta}; permitidos: ${permitidos.join(', ') || '(nenhum)'}`));
