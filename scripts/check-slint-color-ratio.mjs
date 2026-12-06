import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdir, mkdtemp, readFile, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';

const urls = process.argv.slice(2);
if (!urls.length) urls.push('http://127.0.0.1:8185/');
const output = resolve('target/slint-color-ratio');
await mkdir(output, { recursive: true });
const profile = await mkdtemp(resolve(output, 'chrome-'));
const chrome = spawn(process.env.CHROME ?? 'C:/Program Files/Google/Chrome/Application/chrome.exe', [
  '--headless=new', '--disable-background-networking', '--no-first-run',
  '--use-angle=swiftshader', '--enable-unsafe-swiftshader',
  '--remote-debugging-port=0', `--user-data-dir=${profile}`, 'about:blank',
], { stdio: 'ignore' });
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

let socket;
try {
  let port;
  for (let attempt = 0; attempt < 60 && !port; attempt++) {
    await sleep(100);
    port = (await readFile(resolve(profile, 'DevToolsActivePort'), 'utf8').catch(() => '')).split(/\r?\n/u)[0];
  }
  assert.ok(port, 'Chrome started');
  const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  socket = new WebSocket(targets.find(target => target.type === 'page').webSocketDebuggerUrl);
  await new Promise((ok, fail) => {
    socket.addEventListener('open', ok, { once: true });
    socket.addEventListener('error', fail, { once: true });
  });
  let nextId = 0;
  const pending = new Map();
  socket.addEventListener('message', ({ data }) => {
    const { id, error, result } = JSON.parse(data);
    const waiter = pending.get(id);
    if (!waiter) return;
    pending.delete(id);
    if (error) waiter.fail(error);
    else waiter.ok(result);
  });
  const send = (method, params = {}) => new Promise((ok, fail) => {
    const id = ++nextId;
    pending.set(id, { ok, fail });
    socket.send(JSON.stringify({ id, method, params }));
  });
  const evaluate = async expression =>
    (await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true })).result.value;
  const mouse = (type, x, y, params = {}) => send('Input.dispatchMouseEvent', { type, x, y, ...params });
  const down = async (x, y, modifiers = 0) => {
    await mouse('mouseMoved', x, y, { modifiers });
    await mouse('mousePressed', x, y, { modifiers, button: 'left', buttons: 1, clickCount: 1 });
  };
  const up = (x, y, modifiers = 0) =>
    mouse('mouseReleased', x, y, { modifiers, button: 'left', buttons: 0, clickCount: 1 });
  const click = async (x, y, modifiers = 0) => {
    await down(x, y, modifiers);
    await up(x, y, modifiers);
    await sleep(120);
  };
  const enter = async () => {
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
    await sleep(120);
  };
  const editHex = async (y, hex) => {
    await click(316, y);
    await send('Input.insertText', { text: hex });
    await enter();
  };

  await send('Page.enable');
  await send('Emulation.setDeviceMetricsOverride', { width: 620, height: 760, deviceScaleFactor: 1, mobile: false });
  await send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'dark' }] });
  const failures = [];
  for (const url of urls) {
    const { host } = new URL(url);
    const prefix = host.replaceAll(':', '-');
    try {
      await send('Page.navigate', { url });
      let wasm;
      for (let attempt = 0; attempt < 100 && !wasm; attempt++) {
        await sleep(100);
        wasm = await evaluate(`performance.getEntriesByType('resource').find(entry => entry.name.endsWith('_bg.wasm'))?.name`);
      }
      assert.ok(wasm, 'gallery loaded WASM');
      await sleep(600);
      const sample = async name => {
        const { data } = await send('Page.captureScreenshot', { format: 'png' });
        await writeFile(resolve(output, `${prefix}-${name}.png`), Buffer.from(data, 'base64'));
        return evaluate(`(async () => {
          const image = await createImageBitmap(await (await fetch("data:image/png;base64,${data}")).blob());
          const context = new OffscreenCanvas(image.width, image.height).getContext("2d");
          context.drawImage(image, 0, 0);
          return [249, 282].map(y => Array.from(context.getImageData(266, y, 1, 1).data).slice(0, 3));
        })()`);
      };
      const measure = rgb => rgb.map(channels => 1 - Math.min(...channels) / Math.max(...channels));
      const verify = (actual, expected, label) => actual.forEach((value, index) => {
        assert.ok(Math.abs(value - expected[index]) < 0.006, `${label}: expected ${expected}, saw ${actual}`);
      });
      await editHex(249, '#FCBDBD');
      await editHex(282, '#FC7E7E');
      // The second swatch has a separate alpha field and composites over a checkerboard.
      await click(450, 282);
      await send('Input.insertText', { text: '100' });
      await enter();
      // Editing alpha selected the peer. Add the source without changing that order.
      const control = { key: 'Control', code: 'ControlLeft', location: 1, windowsVirtualKeyCode: 17 };
      await send('Input.dispatchKeyEvent', { type: 'keyDown', ...control, modifiers: 2 });
      await click(267, 249, 2);
      await send('Input.dispatchKeyEvent', { type: 'keyUp', ...control });
      const initial = measure(await sample('initial'));
      verify(initial, [0.25, 0.5], 'initial S');
      await down(267, 249);
      await mouse('mouseMoved', 327, 249, { buttons: 1 });
      await sleep(150);
      const preview = measure(await sample('preview'));
      await up(327, 249);
      await sleep(150);
      const committed = measure(await sample('commit'));
      await click(196, 682);
      const undone = measure(await sample('undo'));
      await click(310, 682);
      const redone = measure(await sample('redo'));
      console.log(`${wasm}: normalized S (first, second)`, { initial, preview, committed, undone, redone });
      verify(preview, [0.5, 2 / 3], 'positive source motion');
      verify(committed, preview, 'release');
      verify(undone, initial, 'one Undo');
      verify(redone, preview, 'one Redo');
      await click(196, 682);
      const saturation = { key: 's', code: 'KeyS', windowsVirtualKeyCode: 83 };
      await send('Input.dispatchKeyEvent', { type: 'keyDown', ...saturation, text: 's' });
      await down(267, 282);
      await mouse('mouseMoved', 207, 294, { buttons: 1 });
      await sleep(150);
      const reverse = measure(await sample('s-key-second-source'));
      await up(207, 294);
      await send('Input.dispatchKeyEvent', { type: 'keyUp', ...saturation });
      console.log('S held, source switched, negative motion:', reverse);
      verify(reverse, [0.125, 0.25], 'negative saturation-only motion, second swatch is source');
    } catch (error) {
      failures.push(`${url} ${error.message}`);
    }
  }
  assert.deepEqual(failures, []);
} finally {
  socket?.close();
  chrome.kill();
}
