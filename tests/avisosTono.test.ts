import { test } from 'node:test';
import { strict as assert } from 'node:assert';
import { readFileSync } from 'node:fs';

const leer = (ruta: string) => readFileSync(new URL(`../${ruta}`, import.meta.url), 'utf8');
const css = leer('src/components/Asistente.css');
const vistasCss = leer('src/components/Vistas.css');
const respuestas = leer('src/components/RespuestasDiscord.tsx');
const asistente = leer('src/components/AsistenteView.tsx');

/** Reglas CSS de un selector exacto (solo la primera). */
const regla = (fuente: string, selector: string) => {
  const i = fuente.indexOf(`${selector} {`);
  assert.ok(i >= 0, `existe la regla ${selector}`);
  return fuente.slice(i, fuente.indexOf('}', i));
};

/** Etiquetas de apertura que llevan la clase asistente__aviso. */
const avisos = (src: string) => src.match(/<(?:div|p)\s+className="asistente__aviso[^"]*"[^>]*>/g) ?? [];

test('el aviso base usa el tono informativo del tema, no el de error', () => {
  const base = regla(css, '.asistente__aviso');
  assert.match(base, /var\(--info\)/);
  assert.doesNotMatch(base, /--danger/);
  assert.match(regla(css, '.asistente__aviso--error'), /--danger/);
  assert.match(regla(css, '.asistente__aviso--advertencia'), /--warning/);
});

test('«El bot solo responde mientras ARGUS está abierto» es un aviso informativo', () => {
  const i = respuestas.indexOf("t('The bot only replies while ARGUS is open.')");
  assert.ok(i > 0);
  const apertura = respuestas.lastIndexOf('<div className="asistente__aviso', i);
  const etiqueta = respuestas.slice(apertura, respuestas.indexOf('>', apertura) + 1);
  assert.match(etiqueta, /asistente__aviso--info/);
  assert.doesNotMatch(etiqueta, /--error/);
});

test('cada aviso declara su tono y el de error solo se usa en alertas', () => {
  const todos = [...avisos(respuestas), ...avisos(asistente)];
  assert.ok(todos.length >= 8, `avisos encontrados: ${todos.length}`);
  for (const a of todos) {
    assert.match(a, /asistente__aviso--(info|advertencia|error|lectura)\b/, a);
    if (a.includes('asistente__aviso--error')) assert.match(a, /role="alert"/, a);
    else assert.doesNotMatch(a, /role="alert"/, a);
  }
});

test('la advertencia de Administrador en Roles no usa el color de error', () => {
  const admin = regla(vistasCss, '.rol-form__admin');
  assert.match(admin, /--warning/);
  assert.doesNotMatch(admin, /--danger/);
});
