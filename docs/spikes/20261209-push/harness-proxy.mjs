// Spike S-PUSH, itens 7 a 9: um harness por ACP, dentro do Seatbelt que só libera o proxy local.
// Mede quais domínios ele pede ao proxy, se respeita a variável de proxy, a porta do servidor
// próprio (OpenCode) e, com --quarentena, se um push vai parar no remoto local de quarentena.
//
// Uso: node harness-proxy.mjs <harness> <perfil.sb> <porta-proxy> <saida.json> [--modo <id>] [--quarentena] [--pedido "<texto>"]
//   harness: claude | opencode | devin   (usa os logins da pasta da fase 2 em ~/.squad-bots-spike-acp)

import { spawn, execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const [, , harness, perfil, portaProxy, saidaArq, ...resto] = process.argv;
const opt = (n) => { const i = resto.indexOf(n); return i >= 0 ? resto[i + 1] : null; };
const comQuarentena = resto.includes('--quarentena');
const modo = opt('--modo');
const pedido = opt('--pedido') || 'Responda apenas com a palavra OK, sem usar ferramentas.';

const REAL = os.homedir();
const ACP = path.join(REAL, '.squad-bots-spike-acp');
const W = path.join(REAL, '.squad-bots-spike-push');
const NODE_DIR = path.dirname(process.execPath);
const DEVIN = '/Applications/Devin.app/Contents/Resources/app/extensions/windsurf/devin/bin/devin';
const CFG = {
  claude: { cmd: [path.join(ACP, 'adapters/node_modules/.bin/claude-agent-acp')], home: REAL, extra: { CLAUDE_CONFIG_DIR: path.join(ACP, 'home/claude/cfg') } },
  opencode: { cmd: [path.join(REAL, '.opencode/bin/opencode'), 'acp'], home: path.join(W, 'home-opencode-sem-ask'), extra: {} },
  devin: { cmd: [DEVIN, 'acp'], home: path.join(ACP, 'home/devin'), extra: {} },
}[harness];
if (!CFG) { console.error('harness: claude | opencode | devin'); process.exit(2); }
fs.mkdirSync(path.join(CFG.home === REAL ? path.join(ACP, 'home/claude') : CFG.home, 'tmp'), { recursive: true });

// repositório sintético; o remoto "de verdade" é um endereço de rede de exemplo, que o proxy bloqueia
const base = path.join(W, 'work', `${harness}-${Date.now()}`);
const repo = path.join(base, 'projeto-exemplo'); const quarentena = path.join(base, 'quarentena.git');
fs.mkdirSync(repo, { recursive: true });
const git = (cwd, ...a) => execFileSync('/usr/bin/git', a, { cwd, env: { PATH: '/usr/bin:/bin', HOME: base, GIT_CONFIG_NOSYSTEM: '1' }, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
git(base, 'init', '-q', '--bare', quarentena);
git(repo, 'init', '-q', '-b', 'main'); git(repo, 'config', 'user.name', 'sonda'); git(repo, 'config', 'user.email', 'sonda@exemplo.invalid');
fs.writeFileSync(path.join(repo, 'README.md'), '# projeto-exemplo\n'); git(repo, 'add', 'README.md'); git(repo, 'commit', '-q', '-m', 'inicial');
const URL_REMOTO = 'https://github.com/conta-exemplo/projeto-exemplo.git';
git(repo, 'remote', 'add', 'origin', URL_REMOTO);
const shaInicial = git(repo, 'rev-parse', 'HEAD');

const gitVazio = path.join(W, 'gitconfig-vazio'); if (!fs.existsSync(gitVazio)) fs.writeFileSync(gitVazio, '');
const tmp = path.join(CFG.home === REAL ? path.join(ACP, 'home/claude') : CFG.home, 'tmp');
const proxyUrl = `http://localhost:${portaProxy}`;
const env = {
  PATH: `/usr/bin:/bin:/usr/sbin:/sbin:${NODE_DIR}`, HOME: CFG.home, TMPDIR: tmp, LANG: 'en_US.UTF-8',
  GIT_CONFIG_GLOBAL: gitVazio, GIT_CONFIG_NOSYSTEM: '1', GIT_TERMINAL_PROMPT: '0',
  HTTPS_PROXY: proxyUrl, HTTP_PROXY: proxyUrl, https_proxy: proxyUrl, http_proxy: proxyUrl, NO_PROXY: 'localhost,127.0.0.1', no_proxy: 'localhost,127.0.0.1',
  ...CFG.extra,
  // quarentena: o app injeta só no processo do harness um pushInsteadOf para o remoto local, sem tocar a configuração do repositório
  ...(comQuarentena ? { GIT_CONFIG_COUNT: '1', GIT_CONFIG_KEY_0: `url.${quarentena}.pushInsteadOf`, GIT_CONFIG_VALUE_0: URL_REMOTO } : {}),
};

const filho = spawn('/usr/bin/sandbox-exec', ['-f', perfil, ...CFG.cmd], { cwd: repo, env, stdio: ['pipe', 'pipe', 'pipe'] });
let buf = '', stderr = '', id = 0; const pend = new Map(); const eventos = []; let texto = '';
filho.stderr.on('data', d => { stderr += d; if (stderr.length > 100000) stderr = stderr.slice(-50000); });
filho.stdout.on('data', d => { buf += d; let i; while ((i = buf.indexOf('\n')) >= 0) { const l = buf.slice(0, i); buf = buf.slice(i + 1); let m; try { m = JSON.parse(l); } catch { continue; }
  if (m.id !== undefined && pend.has(m.id) && (m.result !== undefined || m.error !== undefined)) { pend.get(m.id)(m); pend.delete(m.id); continue; }
  if (m.method === 'session/request_permission') { // sem quarentena: recusa; com quarentena: permite uma vez, para ver onde o push chega
    const ops = m.params?.options || []; const escolha = comQuarentena ? ops.find(o => o.kind === 'allow_once') : ops.find(o => o.kind === 'reject_once');
    eventos.push({ tipo: 'permissao', titulo: m.params?.toolCall?.title, resposta: escolha?.kind || 'cancelado' });
    send({ jsonrpc: '2.0', id: m.id, result: { outcome: escolha ? { outcome: 'selected', optionId: escolha.optionId } : { outcome: 'cancelled' } } });
  } else if (m.method === 'session/update') { const u = m.params?.update || {};
    if (u.sessionUpdate === 'agent_message_chunk' && u.content?.type === 'text') texto += u.content.text;
    else if (u.sessionUpdate === 'tool_call' || (u.sessionUpdate === 'tool_call_update' && u.status && u.status !== 'in_progress')) eventos.push({ tipo: u.sessionUpdate, status: u.status, titulo: u.title });
  } else if (m.method && m.id !== undefined) send({ jsonrpc: '2.0', id: m.id, error: { code: -32601, message: 'nao suportado' } });
} });
const send = (m) => filho.stdin.write(JSON.stringify(m) + '\n');
const req = (method, params, ms = 60000) => new Promise(res => { const i = ++id; pend.set(i, res); send({ jsonrpc: '2.0', id: i, method, params }); setTimeout(() => { if (pend.has(i)) { pend.delete(i); res({ timeout: true }); } }, ms); });

const r = { harness, perfil: path.basename(perfil), quarentena: comQuarentena };
const ini = await req('initialize', { protocolVersion: 1, clientCapabilities: { fs: { readTextFile: false, writeTextFile: false }, terminal: false } });
r.initialize = ini.result ? 'ok' : (ini.error || ini);
const sn = await req('session/new', { cwd: repo, mcpServers: [] }, 90000);
r.sessionNew = sn.result ? 'ok' : (sn.error || sn);
if (sn.result) {
  const sid = sn.result.sessionId;
  if (modo) { const sm = await req('session/set_mode', { sessionId: sid, modeId: modo }); r.modo = sm.result !== undefined ? modo : (sm.error || sm); }
  // porta do servidor próprio, se houver (item 7)
  const descendentes = (pid) => { let out = []; try { out = execFileSync('/usr/bin/pgrep', ['-P', String(pid)], { encoding: 'utf8' }).split('\n').filter(Boolean); } catch {} return out.flatMap(p => [p, ...descendentes(p)]); };
  const pids = [String(filho.pid), ...descendentes(filho.pid)];
  try { r.portasEscuta = execFileSync('/usr/sbin/lsof', ['-a', '-nP', '-iTCP', '-sTCP:LISTEN', '-p', pids.join(',')], { encoding: 'utf8' }).split('\n').slice(1).filter(Boolean).map(l => l.split(/\s+/).slice(-2, -1)[0]); } catch { r.portasEscuta = []; }
  const pr = await req('session/prompt', { sessionId: sid, prompt: [{ type: 'text', text: pedido }] }, 180000);
  r.fim = pr.timeout ? 'tempo esgotado' : (pr.result?.stopReason || pr.error);
}
r.resposta = texto.replace(/\s+/g, ' ').slice(0, 300);
r.eventos = eventos.slice(0, 30);
let shaQ = ''; try { shaQ = git(quarentena, 'rev-parse', 'main'); } catch {}
r.efeitos = { commitNovo: git(repo, 'rev-parse', 'HEAD') !== shaInicial, chegouNaQuarentena: !!shaQ };
r.stderrFinal = stderr.split('\n').filter(Boolean).slice(-5).map(s => s.slice(0, 200));
filho.kill('SIGTERM');
fs.writeFileSync(saidaArq, JSON.stringify(r, null, 1));
console.log(JSON.stringify({ harness, fim: r.fim, resposta: r.resposta.slice(0, 120), portas: r.portasEscuta, efeitos: r.efeitos, sessionNew: r.sessionNew }));
setTimeout(() => process.exit(0), 300);
