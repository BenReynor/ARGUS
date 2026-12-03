import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';
import ts from 'typescript';
// @ts-expect-error: módulo .mjs sin tipos
import { backendSimulado } from '../scripts/e2e-mock.mjs';

/** Nombres de comando literales pasados a invoke() en un archivo TS/TSX. */
function comandosInvocados(archivo: string): string[] {
  const texto = readFileSync(archivo, 'utf8');
  const fuente = ts.createSourceFile(archivo, texto, ts.ScriptTarget.Latest, true, archivo.endsWith('.tsx') ? ts.ScriptKind.TSX : ts.ScriptKind.TS);
  const nombres: string[] = [];
  const visitar = (nodo: ts.Node) => {
    if (ts.isCallExpression(nodo) && ts.isIdentifier(nodo.expression) && nodo.expression.text === 'invoke' && nodo.arguments.length) {
      const arg = nodo.arguments[0];
      if (ts.isStringLiteral(arg) || ts.isNoSubstitutionTemplateLiteral(arg)) nombres.push(arg.text);
    }
    ts.forEachChild(nodo, visitar);
  };
  visitar(fuente);
  return nombres;
}

function archivosDe(dir: string): string[] {
  const out: string[] = [];
  for (const n of readdirSync(dir)) {
    const p = join(dir, n);
    if (statSync(p).isDirectory()) out.push(...archivosDe(p));
    else if (/\.(ts|tsx)$/.test(n)) out.push(p);
  }
  return out;
}

function manejadoresDelMock(idioma = 'es'): Record<string, (a: unknown) => unknown> {
  const g = globalThis as unknown as { window?: Record<string, unknown> };
  const previo = g.window;
  g.window = {};
  try {
    backendSimulado(idioma);
    return g.window.__e2eManejadores as Record<string, (a: unknown) => unknown>;
  } finally {
    g.window = previo;
  }
}

test('el mock de las capturas simula todo comando de src/api/tauri.ts', () => {
  const comandos = new Set(comandosInvocados('src/api/tauri.ts'));
  assert.ok(comandos.size > 50, `se esperaban muchos comandos en tauri.ts y hay ${comandos.size}`);
  const mock = manejadoresDelMock();
  const faltan = [...comandos].filter((c) => typeof mock[c] !== 'function');
  assert.deepEqual(faltan, [], `comandos sin simular en scripts/e2e-mock.mjs: ${faltan.join(', ')}`);
});

test('el mock simula también los invoke directos del resto de la interfaz', () => {
  const mock = manejadoresDelMock();
  const faltan = new Set<string>();
  for (const f of archivosDe('src')) for (const c of comandosInvocados(f)) if (typeof mock[c] !== 'function') faltan.add(`${c} (${f})`);
  assert.deepEqual([...faltan], []);
});

test('los comandos de Funciones añadidas devuelven datos de ejemplo coherentes', async () => {
  const mock = manejadoresDelMock();
  const roles = (await mock.list_roles({})) as { id: string }[];
  const canales = (await mock.list_channels({})) as { id: string; channel_type: number }[];
  const idsRol = new Set(roles.map((r) => r.id));

  const mensajes = (await mock.worker_messages_get({ guildId: 'x' })) as {
    choice: string; language: string; location_staff_permission: string;
    messages: { key: string; default_text: string; custom: string | null; variables: string[]; required: string[]; max: number }[];
  };
  assert.ok(['app', 'en', 'es'].includes(mensajes.choice));
  assert.equal(mensajes.language, 'es');
  assert.ok(mensajes.messages.length > 0);
  for (const m of mensajes.messages) {
    assert.ok(m.default_text.length <= m.max);
    for (const r of m.required) assert.ok(m.variables.includes(r), `${m.key}: ${r} no está entre sus variables`);
    if (m.custom !== null) assert.ok(m.custom.length <= m.max);
  }

  assert.equal(typeof (await mock.mcp_worker_deploy_setting({ enabled: null })), 'boolean');
  assert.equal(await mock.mcp_worker_deploy_setting({ enabled: true }), true);

  const biblioteca = (await mock.command_library_state({ guildId: 'x' })) as {
    library: { command: { name: string }; portable: boolean; names: Record<string, Record<string, string>> }[]; unlocked: string[]; disabled: string[];
  };
  const nombres = new Set(biblioteca.library.map((e) => e.command.name));
  assert.ok(nombres.size > 0);
  for (const n of [...biblioteca.unlocked, ...biblioteca.disabled]) assert.ok(nombres.has(n), `${n} no está en la biblioteca`);

  const fichas = (await mock.card_forums_get({ guildId: 'x' })) as {
    forums: { channel_id: string; reader_roles: string[]; writer_roles: string[]; statuses: string[] }[]; applied: string[];
  };
  assert.ok(fichas.forums.length > 0);
  for (const f of fichas.forums) {
    assert.equal(canales.find((c) => c.id === f.channel_id)?.channel_type, 15, 'la ficha apunta a un foro del mapa demo');
    for (const r of [...f.reader_roles, ...f.writer_roles]) assert.ok(idsRol.has(r), `rol ${r} inexistente`);
    assert.ok(f.statuses.length > 0);
  }
  for (const a of fichas.applied) assert.ok(fichas.forums.some((f) => f.channel_id === a));
});
