import { test } from 'node:test';
import { strict as assert } from 'node:assert';
import { readFileSync } from 'node:fs';
import { accionesRol, estadoCrearRol, type EntradaAccionesRol } from '../src/rolesAcciones.ts';

const SIN_PERMISO = 'The bot does not have the “Manage Roles” permission on this server';
const libre = { bloqueado: false, esEveryone: false };

const base = (extra: Partial<EntradaAccionesRol> = {}): EntradaAccionesRol => ({
  esEveryone: false, motivoGestion: null, motivoJerarquia: null, motivoBusqueda: null,
  moviendo: false, sobre: libre, bajo: libre, ...extra,
});

test('sin «Gestionar roles», crear, editar, borrar, subir, bajar y duplicar quedan desactivados con el permiso en el tooltip', () => {
  const crear = estadoCrearRol(SIN_PERMISO, true);
  assert.equal(crear.desactivado, true);
  assert.match(crear.motivo ?? '', /Manage Roles/);

  const acc = accionesRol(base({ motivoGestion: SIN_PERMISO, motivoJerarquia: 'jerarquía' }));
  for (const accion of ['editar', 'borrar', 'subir', 'bajar', 'duplicar'] as const) {
    assert.equal(acc[accion].visible, true, accion);
    assert.equal(acc[accion].desactivado, true, accion);
    assert.equal(acc[accion].motivo, SIN_PERMISO, accion);
  }
  // En @everyone, editar y duplicar también dicen el permiso que falta.
  const ev = accionesRol(base({ esEveryone: true, motivoGestion: SIN_PERMISO }));
  assert.equal(ev.editar.motivo, SIN_PERMISO);
  assert.equal(ev.duplicar.motivo, SIN_PERMISO);
});

test('con el permiso, los botones se pueden usar', () => {
  assert.deepEqual(estadoCrearRol(null, true), { visible: true, desactivado: false, motivo: null });
  const acc = accionesRol(base());
  for (const accion of ['editar', 'borrar', 'subir', 'bajar', 'duplicar'] as const) {
    assert.equal(acc[accion].desactivado, false, accion);
    assert.equal(acc[accion].motivo, null, accion);
  }
});

test('@everyone no muestra borrar, subir ni bajar; sí editar y duplicar', () => {
  const acc = accionesRol(base({ esEveryone: true, sobre: libre, bajo: null }));
  assert.equal(acc.borrar.visible, false);
  assert.equal(acc.subir.visible, false);
  assert.equal(acc.bajar.visible, false);
  assert.equal(acc.editar.visible, true);
  assert.equal(acc.editar.desactivado, false);
  assert.equal(acc.duplicar.visible, true);
});

test('un rol no puede bajar por debajo de @everyone ni subir sobre uno bloqueado', () => {
  const acc = accionesRol(base({ sobre: { bloqueado: true, esEveryone: false }, bajo: { bloqueado: false, esEveryone: true } }));
  assert.equal(acc.subir.desactivado, true);
  assert.equal(acc.bajar.desactivado, true);
  assert.equal(acc.editar.desactivado, false);
});

test('RolesView usa el estado de los botones y oculta los de @everyone', () => {
  const vista = readFileSync('src/components/RolesView.tsx', 'utf8');
  for (const accion of ['subir', 'bajar', 'borrar']) assert.match(vista, new RegExp(`acc\\.${accion}\\.visible &&`));
  for (const accion of ['subir', 'bajar', 'editar', 'borrar', 'duplicar']) {
    assert.match(vista, new RegExp(`title=\\{acc\\.${accion}\\.motivo`));
    assert.match(vista, new RegExp(`disabled=\\{acc\\.${accion}\\.desactivado`));
  }
  assert.match(vista, /disabled=\{crear\.desactivado\} title=\{crear\.motivo/);
});
