import { test, afterEach } from 'node:test';
import { strict as assert } from 'node:assert';
import { readFileSync } from 'node:fs';
import React from 'react';
import ReactDOMServer from 'react-dom/server';
import { PermisosBot } from '../src/components/PermisosBot.ts';
import { setIdioma } from '../src/i18n.ts';

const REQUERIDOS = ['Ver canales', 'Gestionar roles', 'Banear miembros'];
const html = (concedidos: string[]) =>
  ReactDOMServer.renderToStaticMarkup(React.createElement(PermisosBot, { requeridos: REQUERIDOS, concedidos }));

/** Trozo de HTML de cada <li>, en orden. */
const items = (salida: string) => salida.match(/<li[\s\S]*?<\/li>/g) ?? [];

afterEach(() => setIdioma('en'));

test('concedidos: icono de correcto y texto «Granted»; los que faltan: icono de aviso, «Missing» y explicación', () => {
  const salida = html(['Ver canales']);
  const [ver, roles, ban] = items(salida);
  assert.equal(items(salida).length, 3);

  assert.match(ver, /dash__permiso--concedido/);
  assert.match(ver, /<svg[^>]*lucide-circle-check/);
  assert.doesNotMatch(ver, /lucide-triangle-alert/);
  assert.match(ver, />Granted</);
  assert.match(ver, />View channels</);
  assert.doesNotMatch(ver, /dash__permiso-nota/);

  for (const [li, nombre] of [[roles, 'Manage roles'], [ban, 'Ban members']]) {
    assert.match(li, /dash__permiso--falta/);
    assert.match(li, /<svg[^>]*lucide-triangle-alert/);
    assert.doesNotMatch(li, /lucide-circle-check/);
    assert.match(li, />Missing</);
    assert.match(li, new RegExp(`>${nombre}<`));
    assert.match(li, /class="dash__permiso-nota"/);
  }
  assert.match(salida, /2 permissions missing/);
});

test('sin recuadros que parezcan casillas: ni insignias ✓/✗ ni checkboxes; los iconos son decorativos', () => {
  const salida = html(['Ver canales']);
  assert.doesNotMatch(salida, /[✓✗]/);
  assert.doesNotMatch(salida, /ui-badge/);
  assert.doesNotMatch(salida, /type="checkbox"/);
  for (const svg of salida.match(/<svg[^>]*>/g) ?? []) assert.match(svg, /aria-hidden="true"/);
});

test('todo concedido: sin aviso de permisos que faltan', () => {
  const salida = html([...REQUERIDOS]);
  assert.doesNotMatch(salida, /lucide-triangle-alert/);
  assert.doesNotMatch(salida, /permissions missing/);
  assert.equal((salida.match(/lucide-circle-check/g) ?? []).length, 3);
});

test('en español los estados y los permisos salen traducidos', () => {
  setIdioma('es');
  const salida = html(['Ver canales']);
  assert.match(salida, />Concedido</);
  assert.match(salida, />Falta</);
  assert.match(salida, />Ver canales</);
  assert.doesNotMatch(salida, />Granted<|>Missing</);
});

test('el estado del Gateway aparece una sola vez: en la barra superior, no en el Panel', () => {
  const panel = readFileSync('src/components/Dashboard.tsx', 'utf8');
  assert.doesNotMatch(panel, /Gateway live|Gateway disconnected|botStatus\.connected/);
  assert.match(panel, /<PermisosBot /);
  const cabecera = readFileSync('src/components/Header.tsx', 'utf8');
  assert.match(cabecera, /t\('Gateway live'\)/);
});
