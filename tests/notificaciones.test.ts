import { test } from 'node:test';
import { strict as assert } from 'node:assert';
import { readFileSync } from 'node:fs';
import {
  agregarNotificacion,
  quitarNotificacion,
  descartarErroresDeOtraSeccion,
  notificacionesVisibles,
  textoContador,
  MAX_VISIBLES,
  type ToastItem,
  type NuevaNotificacion,
} from '../src/notificaciones.ts';

/** Aplica una lista de notificaciones a una cola vacía con ids consecutivos. */
const encolar = (nuevas: NuevaNotificacion[], cola: ToastItem[] = []): ToastItem[] => {
  let id = cola.reduce((m, n) => Math.max(m, n.id), 0) + 1;
  return nuevas.reduce((c, n) => agregarNotificacion(c, n, id++), cola);
};

test('cuatro notificaciones iguales seguidas se agrupan en una con contador «×4»', () => {
  const aviso = { message: 'Could not save', type: 'error' as const, section: 'roles' };
  const cola = encolar([aviso, aviso, aviso, aviso]);
  assert.equal(cola.length, 1);
  assert.equal(cola[0].count, 4);
  assert.equal(textoContador(cola[0]), '×4');
});

test('una notificación sin repetir no muestra contador', () => {
  const cola = encolar([{ message: 'Saved', type: 'success' }]);
  assert.equal(cola[0].count, 1);
  assert.equal(textoContador(cola[0]), null);
});

test('mismo texto con distinto tipo, o no seguidas, no se agrupan', () => {
  const distintoTipo = encolar([
    { message: 'Done', type: 'success' },
    { message: 'Done', type: 'info' },
  ]);
  assert.equal(distintoTipo.length, 2);

  const noSeguidas = encolar([
    { message: 'A', type: 'info' },
    { message: 'B', type: 'info' },
    { message: 'A', type: 'info' },
  ]);
  assert.deepEqual(noSeguidas.map((n) => [n.message, n.count]), [['A', 1], ['B', 1], ['A', 1]]);
});

test('la agrupación conserva el id (no se crea otro toast) y toma la operación más reciente', () => {
  const cola = encolar([
    { message: 'Applied', type: 'success', operationId: 'op-1', botId: 'b' },
    { message: 'Applied', type: 'success', operationId: 'op-2', botId: 'b' },
  ]);
  assert.equal(cola.length, 1);
  assert.equal(cola[0].id, 1);
  assert.equal(cola[0].operationId, 'op-2');
});

test('al cambiar de sección se descartan los errores de otra sección y se conservan el resto', () => {
  const cola = encolar([
    { message: 'Roles failed', type: 'error', section: 'roles' },
    { message: 'Saved', type: 'success', section: 'roles' },
    { message: 'Slow', type: 'warning', section: 'roles' },
    { message: 'Channels failed', type: 'error', section: 'channels' },
  ]);
  const enCanales = descartarErroresDeOtraSeccion(cola, 'channels');
  assert.deepEqual(enCanales.map((n) => n.message), ['Saved', 'Slow', 'Channels failed']);

  const enPanel = descartarErroresDeOtraSeccion(cola, 'dashboard');
  assert.deepEqual(enPanel.map((n) => n.message), ['Saved', 'Slow']);
});

test('quedarse en la misma sección no descarta nada (misma referencia, sin repintar)', () => {
  const cola = encolar([{ message: 'Roles failed', type: 'error', section: 'roles' }]);
  assert.equal(descartarErroresDeOtraSeccion(cola, 'roles'), cola);
});

test('como mucho 3 visibles; al cerrar una aparece la siguiente de la cola', () => {
  assert.equal(MAX_VISIBLES, 3);
  const cola = encolar(['1', '2', '3', '4', '5'].map((m) => ({ message: m, type: 'info' as const })));
  assert.equal(cola.length, 5);
  const visibles = notificacionesVisibles(cola);
  assert.deepEqual(visibles.map((n) => n.message), ['1', '2', '3']);

  const trasCerrar = quitarNotificacion(cola, visibles[0].id);
  assert.deepEqual(notificacionesVisibles(trasCerrar).map((n) => n.message), ['2', '3', '4']);
});

test('una ráfaga de avisos repetidos ocupa una sola plaza visible', () => {
  const cola = encolar([
    ...Array.from({ length: 10 }, () => ({ message: 'Rate limited', type: 'warning' as const })),
    { message: 'Saved', type: 'success' },
  ]);
  assert.deepEqual(notificacionesVisibles(cola).map((n) => [n.message, textoContador(n)]), [
    ['Rate limited', '×10'],
    ['Saved', null],
  ]);
});

test('el store y el componente usan la cola: agrupan, marcan la sección, descartan al navegar y limitan visibles', () => {
  const store = readFileSync(new URL('../src/store/useStore.ts', import.meta.url), 'utf8');
  assert.match(store, /agregarNotificacion\(state\.notifications, \{[^}]*section: state\.activeTab \}/);
  assert.match(store, /setActiveTab:[\s\S]*?descartarErroresDeOtraSeccion\(state\.notifications, tab\)/);
  const comp = readFileSync(new URL('../src/components/Notification.tsx', import.meta.url), 'utf8');
  assert.match(comp, /notificacionesVisibles\(notifications\)\.map/);
  assert.match(comp, /textoContador\(toast\)/);
  assert.match(comp, /toast\.count, onClose\]/);
});
