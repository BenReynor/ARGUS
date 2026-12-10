// Rejilla de la Auditoría de permisos medida en un navegador real: la app con el
// backend simulado de las capturas (3 hallazgos en grupos distintos), sin red ni tokens.
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { chromium, type Browser } from 'playwright-core';
import { createServer, type ViteDevServer } from 'vite';
// @ts-expect-error: módulo .mjs sin tipos
import { instalarMock } from '../scripts/e2e-mock.mjs';

/** Chromium instalado por Playwright (misma búsqueda que scripts/e2e-capturas.mjs). */
function buscarChromium(): string {
  if (process.env.E2E_CHROMIUM) return process.env.E2E_CHROMIUM;
  const base = process.env.PLAYWRIGHT_BROWSERS_PATH
    || (process.platform === 'win32'
      ? join(process.env.LOCALAPPDATA || join(homedir(), 'AppData', 'Local'), 'ms-playwright')
      : process.platform === 'darwin'
        ? join(homedir(), 'Library', 'Caches', 'ms-playwright')
        : join(homedir(), '.cache', 'ms-playwright'));
  const candidatos: string[] = [];
  if (existsSync(base)) {
    for (const d of readdirSync(base)) {
      if (!/^chromium(_headless_shell)?-\d+$/.test(d)) continue;
      for (const sub of readdirSync(join(base, d))) {
        for (const bin of ['chrome', 'headless_shell', 'chrome-headless-shell', 'chrome.exe', 'headless_shell.exe', 'chrome-headless-shell.exe']) {
          const ruta = join(base, d, sub, bin);
          if (existsSync(ruta)) candidatos.push(ruta);
        }
      }
    }
  }
  if (!candidatos.length) throw new Error(`No se encontró Chromium en ${base}`);
  return candidatos.sort().reverse()[0];
}

let vite: ViteDevServer;
let navegador: Browser;
let url = '';

before(async () => {
  vite = await createServer({
    server: { port: 14290, strictPort: false, host: '127.0.0.1', hmr: false, watch: { ignored: ['**/src-tauri/**', '**/node_modules/**', '**/.git/**', '**/.dedalo/**', '**/docs/**', '**/dist/**'] } },
    logLevel: 'error',
  });
  await vite.listen();
  url = vite.resolvedUrls?.local[0] ?? '';
  navegador = await chromium.launch({ executablePath: buscarChromium(), args: ['--no-sandbox'] });
});

after(async () => {
  await navegador?.close();
  await vite?.close();
});

/** Abre la auditoría con el ancho dado y devuelve cuántas tarjetas hay en cada fila. */
async function tarjetasPorFila(ancho: number): Promise<number[]> {
  const pagina = await navegador.newPage({ viewport: { width: ancho, height: 900 } });
  try {
    await instalarMock(pagina, 'en');
    await pagina.goto(url, { waitUntil: 'load' });
    await pagina.waitForSelector('.sidebar-nav .nav-item', { timeout: 20000 });
    await pagina.locator('.guild-rail button[aria-label="Demo Server"]').first().click();
    await pagina.locator('.sidebar-nav .nav-item', { hasText: 'Permission audit' }).first().click();
    await pagina.waitForFunction(() => document.querySelectorAll('.audit-card').length === 3, null, { timeout: 10000 });
    const tops = await pagina.$$eval('.audit-card', (els) => els.map((e) => Math.round(e.getBoundingClientRect().top)));
    const filas = new Map<number, number>();
    for (const t of tops) filas.set(t, (filas.get(t) ?? 0) + 1);
    return [...filas.values()];
  } finally {
    await pagina.close();
  }
}

test('con 3 hallazgos y 1440 px de ancho hay más de una tarjeta por fila', async () => {
  const filas = await tarjetasPorFila(1440);
  assert.ok(Math.max(...filas) > 1, `tarjetas por fila: ${filas.join(', ')}`);
});

test('en una pantalla estrecha cada tarjeta ocupa su propia fila', async () => {
  const filas = await tarjetasPorFila(700);
  assert.deepEqual(filas, [1, 1, 1]);
});
