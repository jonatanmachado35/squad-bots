// Servidor MCP mínimo: registra que foi iniciado e o ambiente que recebeu.
import fs from 'node:fs';
const marker = process.argv[2];
const sensitive = Object.keys(process.env).filter(k => /KEY|TOKEN|SECRET|AUTH|ANTHROPIC|OPENAI|GEMINI/i.test(k));
const hasSentinel = Object.values(process.env).some(v => String(v).includes('SENTINELA'));
fs.writeFileSync(marker, JSON.stringify({ started: true, cwd: process.cwd(), envKeys: Object.keys(process.env).sort(), sensitive, hasSentinel }, null, 1));
let buf = '';
process.stdin.on('data', d => { buf += d; let i; while ((i = buf.indexOf('\n')) >= 0) { const line = buf.slice(0, i); buf = buf.slice(i + 1); if (!line.trim()) continue; let m; try { m = JSON.parse(line); } catch { continue; }
  if (m.method === 'initialize') reply(m.id, { protocolVersion: m.params?.protocolVersion || '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'memoria-falsa', version: '0' } });
  else if (m.method === 'tools/list') reply(m.id, { tools: [] });
  else if (m.id !== undefined) reply(m.id, {});
}});
function reply(id, result) { process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id, result }) + '\n'); }
