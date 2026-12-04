import { test, afterEach } from 'node:test';
import { strict as assert } from 'node:assert';
import { readFileSync } from 'node:fs';
import React from 'react';
import ReactDOMServer from 'react-dom/server';
import { AvisoError } from '../src/components/ui/AvisoError.ts';
import { setIdioma } from '../src/i18n.ts';

const DETALLE = 'HTTP 403: Missing Access (code 50001)';
const html = (el: React.ReactElement) => ReactDOMServer.renderToStaticMarkup(el);

/** Busca en el árbol de elementos el primero que cumple `pred`. */
const buscar = (nodo: unknown, pred: (el: React.ReactElement) => boolean): React.ReactElement | null => {
  if (Array.isArray(nodo)) {
    for (const hijo of nodo) { const r = buscar(hijo, pred); if (r) return r; }
    return null;
  }
  if (!React.isValidElement(nodo)) return null;
  if (pred(nodo)) return nodo;
  return buscar((nodo.props as { children?: unknown }).children, pred);
};

afterEach(() => setIdioma('en'));

test('el aviso usa el estilo de error del tema, título traducido, detalle técnico plegado y botón Retry', () => {
  const salida = html(React.createElement(AvisoError, { mensaje: DETALLE, onReintentar: () => {} }));
  assert.match(salida, /class="ui-estado ui-estado--error ui-aviso-error"/);
  assert.match(salida, /role="alert"/);
  assert.match(salida, /Could not load this section/);
  assert.match(salida, /<details class="ui-aviso-error__detalle"><summary>Technical details<\/summary><pre>HTTP 403: Missing Access \(code 50001\)<\/pre><\/details>/);
  assert.match(salida, /<button type="button" class="ui-btn ui-btn--secundario"[^>]*>Retry<\/button>/);
  // El detalle técnico no se muestra como línea suelta fuera del desplegable.
  assert.equal(salida.split(DETALLE).length, 2);
});

test('en español el texto del aviso sale traducido y el botón dice «Reintentar»', () => {
  setIdioma('es');
  const salida = html(React.createElement(AvisoError, { mensaje: DETALLE, onReintentar: () => {} }));
  assert.match(salida, /No se pudo cargar esta sección/);
  assert.match(salida, /Comprueba la conexión y los permisos del bot/);
  assert.match(salida, /<summary>Detalles técnicos<\/summary>/);
  assert.match(salida, />Reintentar<\/button>/);
  assert.doesNotMatch(salida, />Retry</);
});

test('acepta un título propio de la sección y omite el desplegable sin detalle', () => {
  const salida = html(React.createElement(AvisoError, { titulo: 'Could not load activity.', mensaje: '  ', onReintentar: () => {} }));
  assert.match(salida, /Could not load activity\./);
  assert.doesNotMatch(salida, /<details/);
});

test('pulsar Reintentar llama una vez a onReintentar; mientras reintenta el botón queda desactivado', () => {
  let llamadas = 0;
  const arbol = AvisoError({ mensaje: DETALLE, onReintentar: () => { llamadas++; } });
  const boton = buscar(arbol, (el) => el.type === 'button');
  assert.ok(boton, 'el aviso tiene un botón');
  (boton.props as { onClick: () => void }).onClick();
  assert.equal(llamadas, 1);

  const ocupado = html(React.createElement(AvisoError, { mensaje: DETALLE, reintentando: true, onReintentar: () => {} }));
  assert.match(ocupado, /<button[^>]*disabled=""[^>]*aria-busy="true"|<button[^>]*aria-busy="true"[^>]*disabled=""/);
});

test('las secciones que cargaban datos usan el aviso con Reintentar en vez de la línea de error en crudo', () => {
  const ui = readFileSync('src/components/ui/index.tsx', 'utf8');
  assert.match(ui, /ErrorPanel: React\.FC<AvisoErrorProps> = \(props\) => <AvisoError \{\.\.\.props\} \/>/);
  const vistas = ['ActivityView', 'BackupSettings', 'DestructionAlerts', 'ServiceControls', 'TemplateTransfer', 'MassKick', 'RespuestasDiscord', 'ContextoPersonalidad', 'AsistenteView'];
  for (const v of vistas) {
    const src = readFileSync(`src/components/${v}.tsx`, 'utf8');
    const usos = src.match(/<ErrorPanel\b[\s\S]*?\/>/g) ?? [];
    assert.ok(usos.length > 0, `${v} usa ErrorPanel`);
    for (const uso of usos) assert.match(uso, /onReintentar=/, `${v}: ${uso}`);
  }
  assert.doesNotMatch(readFileSync('src/components/ActivityView.tsx', 'utf8'), /<p role="alert">\{t\('Could not load activity\.'\)\}<\/p>/);
});
