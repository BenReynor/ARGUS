import { test, afterEach } from 'node:test';
import { strict as assert } from 'node:assert';
import { readFileSync } from 'node:fs';
import React from 'react';
import ReactDOMServer from 'react-dom/server';
import { PermisosClaveRol, permisosClave } from '../src/components/PermisosClaveRol.ts';
import { setIdioma } from '../src/i18n.ts';

const bits = (...b: number[]) => b.reduce((acc, x) => acc | (1n << BigInt(x)), 0n).toString();
const html = (permisos: string) =>
  ReactDOMServer.renderToStaticMarkup(React.createElement(PermisosClaveRol, { permisos }));
const etiquetas = (salida: string) => [...salida.matchAll(/class="rol-clave[^"]*"[^>]*>([^<]+)</g)].map((m) => m[1]);
const tooltip = (salida: string) => (salida.match(/title="([^"]*)"/)?.[1] ?? '').replace(/&#x27;/g, "'");

afterEach(() => setIdioma('en'));

test('muestra los permisos clave del rol en orden de importancia', () => {
  // Gestionar canales (4), Gestionar roles (28), Banear (2) + Enviar mensajes (11), que no es clave.
  const salida = html(bits(4, 28, 2, 11));
  assert.deepEqual(etiquetas(salida), ['Manage Roles', 'Manage Channels', 'Moderate']);
  assert.doesNotMatch(salida, /\+\d/);
});

test('como mucho 3 permisos clave y «+N» con los demás; el detalle completo va en el tooltip', () => {
  // Admin, servidor, roles, canales, moderar (timeout 40), mensajes (13).
  const salida = html(bits(3, 5, 28, 4, 40, 13, 11));
  assert.deepEqual(etiquetas(salida), ['Administrator', 'Manage Server', 'Manage Roles', '+3']);
  const tip = tooltip(salida);
  for (const nombre of ['Manage Channels', 'Moderate', 'Manage Messages', 'Send Messages', 'Timeout Members', 'Administrator: every permission']) {
    assert.ok(tip.includes(nombre), `falta «${nombre}» en el tooltip: ${tip}`);
  }
  assert.match(salida, /rol-clave--admin/);
});

test('sin permisos clave dice «No special permissions» y el tooltip lista los que tiene', () => {
  const salida = html(bits(10, 11, 16));
  assert.equal(etiquetas(salida).length, 1);
  assert.match(salida, />No special permissions</);
  assert.match(tooltip(salida), /View Channels/);
  assert.match(tooltip(salida), /Send Messages/);

  const vacio = html('0');
  assert.match(vacio, />No special permissions</);
  assert.match(tooltip(vacio), /No permissions/);
});

test('campo de bits ilegible: no rompe y lo indica', () => {
  const r = permisosClave('no-es-un-numero');
  assert.equal(r.desconocido, true);
  assert.match(html('no-es-un-numero'), /Unknown permissions/);
});

test('bits por encima de 2^53 se leen bien (BigInt)', () => {
  const r = permisosClave(bits(40, 3));
  assert.deepEqual(r.claves, ['Administrator', 'Moderate']);
});

test('en español las etiquetas salen traducidas', () => {
  setIdioma('es');
  assert.deepEqual(etiquetas(html(bits(3, 4, 28, 1, 13))), ['Administrador', 'Gestionar roles', 'Gestionar canales', '+2']);
  assert.match(html(bits(11)), />Sin permisos especiales</);
  assert.match(tooltip(html(bits(11))), /Enviar mensajes/);
});

test('la tabla de Roles usa la columna de permisos clave en lugar de «Tipo»', () => {
  const vista = readFileSync('src/components/RolesView.tsx', 'utf8');
  assert.match(vista, /<th scope="col">\{t\('Key permissions'\)\}<\/th>/);
  assert.doesNotMatch(vista, /t\('Type'\)/);
  assert.match(vista, /<PermisosClaveRol permisos=\{role\.permissions\} \/>/);
});
