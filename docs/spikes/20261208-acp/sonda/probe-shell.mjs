// Cliente ACP de sonda: initialize + session/new, sem session/prompt (nenhuma chamada a modelo).
import { spawn } from 'node:child_process';
import fs from 'node:fs'; import path from 'node:path';
const [,, label, home, workdir, outdir, ...cmd] = process.argv;
fs.mkdirSync(outdir, { recursive: true });
const marker = path.join(outdir, `${label}-mcp.json`);
try { fs.unlinkSync(marker); } catch {}
const env = { ...(process.env.SONDA_SHELL ? { SHELL: process.env.SONDA_SHELL } : {}), PATH: '/usr/bin:/bin:/usr/sbin:/sbin:' + path.dirname(process.execPath), HOME: home, TMPDIR: path.join(home, 'tmp'), LANG: 'en_US.UTF-8' };
fs.mkdirSync(env.TMPDIR, { recursive: true });
const child = spawn(cmd[0], cmd.slice(1), { cwd: workdir, env, stdio: ['pipe', 'pipe', 'pipe'] });
const log = []; let stderr = ''; let buf = ''; let id = 0; const pending = new Map();
child.stderr.on('data', d => { stderr += d; });
child.stdout.on('data', d => { buf += d; let i; while ((i = buf.indexOf('\n')) >= 0) { const line = buf.slice(0, i); buf = buf.slice(i + 1); if (!line.trim()) continue; let m; try { m = JSON.parse(line); } catch { log.push({ nonjson: line.slice(0, 300) }); continue; }
  log.push({ in: m });
  if (m.id !== undefined && pending.has(m.id) && (m.result !== undefined || m.error !== undefined)) { pending.get(m.id)(m); pending.delete(m.id); }
  else if (m.method && m.id !== undefined) { // pedido do agent ao cliente: recusar
    send({ jsonrpc: '2.0', id: m.id, error: { code: -32601, message: 'sonda: nao suportado' } }); }
}});
function send(m) { log.push({ out: m }); child.stdin.write(JSON.stringify(m) + '\n'); }
function req(method, params, ms = 20000) { const myId = ++id; return new Promise(res => { pending.set(myId, res); send({ jsonrpc: '2.0', id: myId, method, params }); setTimeout(() => { if (pending.has(myId)) { pending.delete(myId); res({ timeout: true }); } }, ms); }); }
const result = { label, cmd: cmd.join(' ') };
child.on('error', e => { result.spawnError = String(e); });
const init = await req('initialize', { protocolVersion: 1, clientCapabilities: { fs: { readTextFile: false, writeTextFile: false }, terminal: false }, clientInfo: { name: 'sonda-squad-bots', version: '0' } });
result.initialize = init.result ?? init.error ?? init;
const sn = await req('session/new', { cwd: workdir, mcpServers: [{ name: 'memoria-falsa', command: process.execPath, args: [path.resolve(path.dirname(new URL(import.meta.url).pathname), 'fake-mcp.mjs'), marker], env: [{ name: 'MEMORIA_PROJETO', value: 'projeto-exemplo' }] }] });
result.sessionNew = sn.result ? { ok: true, keys: Object.keys(sn.result), sessionId: sn.result.sessionId, modes: sn.result.modes, models: sn.result.models ? { current: sn.result.models.currentModelId, count: sn.result.models.availableModels?.length } : undefined } : (sn.error ?? sn);
await new Promise(r => setTimeout(r, 4000));
result.mcpMarker = fs.existsSync(marker) ? JSON.parse(fs.readFileSync(marker, 'utf8')) : null;
child.kill('SIGTERM');
result.stderrTail = stderr.split('\n').filter(Boolean).slice(-8).map(s => s.slice(0, 240));
fs.writeFileSync(path.join(outdir, `${label}-stderr.txt`), stderr); fs.writeFileSync(path.join(outdir, `${label}-log.json`), JSON.stringify(log, null, 1));
fs.writeFileSync(path.join(outdir, `${label}-result.json`), JSON.stringify(result, null, 1));
console.log(JSON.stringify(result, null, 1));
setTimeout(() => process.exit(0), 300);
