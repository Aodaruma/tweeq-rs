// Drives the normal gallery's WASM canvas through Chrome, without a native window.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdtemp, readFile, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { checkPanels } from './slint-panel-regression.mjs';
import { checkModals } from './slint-modal-regression.mjs';
import { checkAppTools } from './slint-app-tools-regression.mjs';
import { checkAppShell } from './slint-app-shell-regression.mjs';

const panels = process.argv.includes('--panels');
const modals = process.argv.includes('--modals');
const appTools = process.argv.includes('--app-tools');
const floatingPadding = process.argv.includes('--floating-padding');
const appShell = process.argv.includes('--app-shell');
const external = process.argv.includes('--external');
const visualFixes = process.argv.includes('--visual-fixes');
const url = process.argv[2] && !process.argv[2].startsWith('--') ? process.argv[2]
  : appShell ? `http://127.0.0.1:${external ? 8196 : 8195}/`
  : appTools ? `http://127.0.0.1:${external ? 8193 : 8192}/`
  : external ? 'http://127.0.0.1:8191/'
  : modals ? 'http://127.0.0.1:8190/' : panels ? 'http://127.0.0.1:8189/' : 'http://127.0.0.1:8188/';
const galleryTail = ['8192', '8194', '8195', '8197'].includes(new URL(url).port) ? 95 : 0;
const prefix = appShell ? `slint-app-shell-${new URL(url).port}`
  : floatingPadding ? `slint-floating-padding-${new URL(url).port}`
  : appTools ? (external ? 'slint-app-tools-external' : 'slint-app-tools')
  : galleryTail ? `slint-app-tools-${new URL(url).port}-${modals ? 'modals' : panels ? 'panels' : 'workspace'}`
  : external ? 'slint-modals-external' : modals ? 'slint-modals'
  : new URL(url).port === '8190' ? `slint-modals-${panels ? 'panels' : 'workspace'}`
    : panels ? 'slint-panels' : new URL(url).port === '8189' ? 'slint-panels-workspace' : 'slint-workspace';
const sleep = ms => new Promise(done => setTimeout(done, ms));
const profile = await mkdtemp(resolve(`target/${prefix}-chrome-`));
const chrome = spawn(process.env.CHROME_PATH ?? 'C:/Program Files/Google/Chrome/Application/chrome.exe', [
  '--headless=new', '--disable-background-networking', '--no-first-run',
  '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--remote-debugging-port=0',
  `--user-data-dir=${profile}`, 'about:blank',
], { stdio: 'ignore' });
let socket;

try {
  let port;
  for (let i = 0; i < 60 && !port; i++) {
    const file = await readFile(resolve(profile, 'DevToolsActivePort'), 'utf8').catch(() => '');
    port = file.split(/\r?\n/u)[0];
    if (!port) await sleep(100);
  }
  assert.ok(port, 'Chrome debugging port');
  const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  socket = new WebSocket(pages.find(page => page.type === 'page').webSocketDebuggerUrl);
  await new Promise((done, reject) => {
    socket.addEventListener('open', done, { once: true });
    socket.addEventListener('error', reject, { once: true });
  });
  const pending = new Map();
  const errors = [];
  let sequence = 0;
  socket.addEventListener('message', ({ data }) => {
    const message = JSON.parse(data);
    if (message.method === 'Runtime.exceptionThrown') errors.push(message.params.exceptionDetails);
    const callback = pending.get(message.id);
    if (callback) {
      pending.delete(message.id);
      message.error ? callback.reject(message.error) : callback.done(message.result);
    }
  });
  const cdp = (method, params = {}) => new Promise((done, reject) => {
    const id = ++sequence;
    pending.set(id, { done, reject });
    socket.send(JSON.stringify({ id, method, params }));
  });
  const js = async expression => {
    const result = await cdp('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    assert.ok(!result.exceptionDetails, JSON.stringify(result.exceptionDetails));
    return result.result.value;
  };
  const size = (width, height) => cdp('Emulation.setDeviceMetricsOverride', {
    width, height, deviceScaleFactor: 1, mobile: false,
  });
  const mouse = (type, x, y, args = {}) => cdp('Input.dispatchMouseEvent', { type, x, y, ...args });
  const move = (x, y, buttons = 0) => mouse('mouseMoved', x, y, { buttons });
  const press = (x, y) => mouse('mousePressed', x, y, { button: 'left', buttons: 1, clickCount: 1 });
  const release = (x, y) => mouse('mouseReleased', x, y, { button: 'left', clickCount: 1 });
  const click = async (x, y) => {
    await move(x, y); await press(x, y); await release(x, y);
    await sleep(55);
  };
  const wheel = async (x, y, deltaX, deltaY, modifiers = 0) => {
    await mouse('mouseMoved', x, y, { modifiers });
    await mouse('mouseWheel', x, y, { deltaX, deltaY, modifiers });
  };
  const alt = (type, modifiers) => cdp('Input.dispatchKeyEvent', {
    type, modifiers, key: 'Alt', code: 'AltLeft', windowsVirtualKeyCode: 18, location: 1,
  });
  const zoom = (x, y, deltaY) => wheel(x, y, 0, deltaY, 1);
  const getImage = async name => {
    const { data } = await cdp('Page.captureScreenshot', { format: 'png' });
    if (name) await writeFile(resolve(`target/${prefix}-${name}.png`), Buffer.from(data, 'base64'));
    return data;
  };
  const pixels = (image, code) => js(`(async () => {
    const bitmap = await createImageBitmap(await(await fetch("data:image/png;base64,${image}")).blob());
    const ctx = new OffscreenCanvas(bitmap.width, bitmap.height).getContext("2d");
    ctx.drawImage(bitmap, 0, 0);
    const {data} = ctx.getImageData(0, 0, bitmap.width, bitmap.height);
    const pixel = (x, y) => {const i = (y * bitmap.width + x) * 4; return [data[i], data[i+1], data[i+2]];};
    const same = (x, y, rgb) => pixel(x,y).every((v,i) => v === rgb[i]);
    const span = (y, f) => {
      const result = [];
      for (let x = 0; x < bitmap.width; x++) if (f(...pixel(x, y))) {
        if (result.at(-1)?.[1] === x) result.at(-1)[1]++;
        else result.push([x, x + 1]);
      }
      return result;
    };
    ${code}
  })()`);
  const timelineGeometry = image => pixels(image, `
    const fill = [244,244,248];
    const xMid = bitmap.width >> 1;
    let bottom = bitmap.height - 34;
    while (bottom > 0 && !same(xMid,bottom,fill)) bottom--;
    if (!bottom) return null;
    const [left,right] = span(bottom, (r,g,b) => r===244 && g===244 && b===248)
      .find(([a,b]) => a <= xMid && xMid < b);
    const y = bottom - 95;
    const clips = span(y+24, (r,g,b) => b > 220 && r < 65 && g < 65);
    const scrollbar = span(y+90,(r,g,b) => r>=190&&r<=211&&g>=190&&g<=211&&b>=195&&b<=217);
    const controls = span(y+107, (r,g,b) => b > 220 && r < 65 && g < 65)
      .filter(([a,b]) => b-a > 20).map(([a,b]) => Math.round((a+b)/2));
    return {left,right,y,clips,scrollbar,controls};
  `);
  const textMask = (image, x, y, w, h) => pixels(image, `
    let mask = "";
    for(let y = ${y}; y < ${y+h}; y++) for(let x = ${x}; x < ${x+w}; x++)
      mask += pixel(x,y)[0] < 150 ? "1" : "0";
    return mask;
  `);
  const checkClose = (actual, expected, description) =>
    assert.ok(Math.abs(actual - expected) <= 2, `${description}: ${actual}, expected ${expected}`);

  await cdp('Page.enable');
  await cdp('Runtime.enable');
  if ((appTools || appShell) && external) await size(640, 540);
  else await size(external ? 520 : 620, external ? 480 : 700);
  await cdp('Page.navigate', { url });
  let wasm;
  for (let i = 0; i < 100 && !wasm; i++) {
    await sleep(120);
    wasm = await js(`performance.getEntriesByType("resource").find(e => e.name.endsWith("_bg.wasm"))?.name`);
  }
  assert.ok(wasm, 'WASM loaded');
  console.log(wasm);
  await sleep(550);
  if (appShell) {
    await checkAppShell({ cdp, click, getImage, js, pixels, size, sleep, wheel }, {
      external, survey: process.argv.includes('--survey'),
      trace: process.argv.includes('--touch-trace'),
    });
    assert.deepEqual(errors, [], 'no runtime errors');
  } else if (appTools) {
    await checkAppTools({ cdp, click, getImage, js, move, pixels, press, release, size, sleep, wheel }, {
      external, survey: process.argv.includes('--survey'), floatingPadding,
      before: process.argv.includes('--before'), paletteQuery: process.argv.includes('--palette-query'),
    });
    assert.deepEqual(errors, [], 'no runtime errors');
  } else if (modals || external) {
    await checkModals({ cdp, click, getImage, js, move, pixels, size, sleep, wheel }, {
      external, galleryTail, survey: process.argv.includes('--survey'),
    });
    assert.deepEqual(errors, [], 'no runtime errors');
  } else if (panels) {
    await checkPanels({
      cdp, click, getImage, move, pixels, press, release, sleep, wheel,
      galleryTail, survey: process.argv.includes('--survey'),
    });
    assert.deepEqual(errors, [], 'no runtime errors');
  } else {
  const alignTimeline = async (x = 50) => {
    await wheel(x, 530, 0, 4000);
    await sleep(300);
    if (galleryTail) { await wheel(x, 530, 0, -galleryTail); await sleep(250); }
    let geometry = await timelineGeometry(await getImage());
    if ((galleryTail || new URL(url).port === '8190') && (!geometry || geometry.y < 12)) {
      await wheel(x, 530, 0, -125);
      await sleep(250);
      geometry = await timelineGeometry(await getImage());
    }
    if (geometry && geometry.y < 493) {
      await wheel(x, 530, 0, geometry.y - 503);
      await sleep(260);
    }
  };
  await alignTimeline();
  const initial = await getImage('initial');
  const initialGeometry = await timelineGeometry(initial);
  console.log('Initial viewport:', initialGeometry);
  assert.ok(initialGeometry, 'Workspace example is visible');
  if (!process.argv.includes('--survey')) {
    const { left, right, y, controls } = initialGeometry;
    assert.equal(right - left, 480);
    const [center, show, reset, close] = controls;
    assert.equal(controls.length, 4);
    const hitMask = image => textMask(image, left + 152, y - 23, 115, 23);
    const finishedMask = image => textMask(image, left + 64, y - 23, 88, 23);
    const zoomMask = image => textMask(image, left, y - 23, 64, 23);
    const viewMask = image => textMask(image, left + 44, y - 47, 290, 20);
    const command = async x => { await click(x, y + 112); await move(30, y); };
    const childY = y + 32;
    const unchanged = await hitMask(initial);
    await click(left - 10, childY);
    await click(right + 10, childY);
    assert.equal(await hitMask(await getImage()), unchanged, 'both overhanging button parts reject hits');
    await click(left + 12, childY);
    const leftHit = await hitMask(await getImage('left-hit'));
    assert.notEqual(leftHit, unchanged, 'left child works within clip');
    await click(right - 12, childY);
    const rightHit = await hitMask(await getImage('right-hit'));
    assert.notEqual(rightHit, leftHit, 'right child works within clip');

    const rulerMarks = image => pixels(image, `
      const runs = [];
      for (let y = ${y-143}; y < ${y-45}; y++) {
        const marker = span(y,(r,g,b) => r===239&&g===130&&b===67);
        if (!marker.length) continue;
        const [a,b] = marker[0];
        const previous = runs.at(-1);
        if (previous?.end === y) {
          previous.end++;
          previous.left = Math.min(previous.left,a);
          previous.right = Math.max(previous.right,b);
        } else {
          runs.push({end:y+1,left:a,right:b});
        }
      }
      const [first,last] = runs;
      const x = ${left};
      return {x, center: [first.end-3,first.left], custom: [last.end-3,last.left],
        ticks: Array.from({length:20},(_,i) => pixel(x+i*10,first.end+1)[0]<150),
        labelColumns: Array.from({length:40},(_,i) => {
          if (i%10===0) return false;
          for (let y=first.end-16;y<first.end-7;y++) if (pixel(x+i,y)[0] < 210) return true;
          return false;
        }),
        grid: pixel(x+10,last.end+1),
        customTick: pixel(x+25,last.end+1), background: pixel(x+26,last.end+1)};
    `);
    const marks = await rulerMarks(initial);
    assert.ok(marks.ticks.every(Boolean), 'integer ticks are 10px apart');
    assert.ok(marks.customTick[0] < marks.background[0] && marks.customTick[0] > 150, 'custom mark is translucent');
    if (visualFixes) {
      assert.ok(marks.labelColumns.slice(4,14).some(Boolean), 'the first default label is visible');
      assert.ok(!marks.labelColumns.slice(15,20).some(Boolean), 'skip the next label without removing its line');
      assert.ok(marks.labelColumns.slice(24,34).some(Boolean), 'the next spaced label is visible');
      assert.deepEqual(marks.grid, [217,217,224], 'custom labels can sit over integer grid lines');
      await getImage('ruler-spaced-labels');
    }
    await move(marks.x + 100, marks.center[0]);
    await press(marks.x + 100, marks.center[0]);
    await move(marks.x + 150, marks.center[0], 1);
    await release(marks.x + 150, marks.center[0]);
    const rulerMoved = await rulerMarks(await getImage('ruler-drag'));
    checkClose(rulerMoved.center[1] - marks.center[1], 50, 'host mark moves from 20 to 25');
    checkClose(rulerMoved.custom[1] - marks.custom[1], 50, 'custom ruler shares the host value');

    checkClose(initialGeometry.scrollbar[0][0] - left, 0, 'initial scroll indicator');
    checkClose(initialGeometry.scrollbar[0][1] - initialGeometry.scrollbar[0][0], 32, 'scroll indicator width');
    const trackRows = await pixels(initial, `
      return [86,87,88,89,90,91,92,93,94,95].filter(dy => {
        const [r,g,b] = pixel(${left+16}, ${y} + dy);
        return r>=190 && r<=211 && g>=190 && g<=211 && b>=195 && b<=217;
      });
    `);
    assert.deepEqual(trackRows, [88, 89, 90, 91, 92, 93], '6px rounded indicator and 2px bottom margin');
    await wheel(left + 180, childY, 120, 0);
    await sleep(150);
    const panned = await getImage('pan-120');
    const pan = await timelineGeometry(panned);
    checkClose(pan.clips[0][0] - left, 120, 'Clip [4, 6) starts at x120 after pan');
    checkClose(pan.scrollbar[0][0] - left, 8, 'scroll indicator moves by 8px');
    assert.equal(await finishedMask(panned), await finishedMask(initial), 'idle and horizontal wheel never finish a zoom');
    await click(left + 131, childY);
    const hostClipHit = await hitMask(await getImage('clip-hit'));
    assert.notEqual(hostClipHit, leftHit, 'panned host child is clickable');
    assert.notEqual(hostClipHit, rightHit, 'panned host child records its own result');
    await wheel(left + 180, childY, 0, -55);
    await sleep(190);
    const parentScrolled = await timelineGeometry(await getImage('parent-scroll'));
    assert.ok(parentScrolled?.y > y + 40, 'vertical wheel reaches the gallery parent');
    await alignTimeline(42);
    assert.equal(await viewMask(await getImage()), await viewMask(panned), 'vertical wheel leaves timeline unchanged');

    await alt('keyDown', 1);
    // Round the pixel delta up so its f32 conversion does not put the left
    // edge infinitesimally below frame 3. The Rust test uses an exact p90.
    const deltaFor90 = Math.ceil(Math.log(1.5) / Math.log(1.003) * 1000) / 1000;
    await zoom(left + 180, childY, -deltaFor90);
    await alt('keyUp', 0);
    await sleep(385);
    const zoomed = await getImage('anchored-zoom');
    const anchor = await timelineGeometry(zoomed);
    const [start, end] = anchor.clips[0];
    checkClose(start - left, 90, 'zoomed Clip starts at frame 4 x90');
    checkClose((start + end) / 2 - left, 180, 'frame 5 stays at x180');
    checkClose(end - start, 180, 'two-frame clip is 180px at p90');
    assert.notEqual(await finishedMask(zoomed), await finishedMask(panned), 'wheel zoom finishes once');

    await command(reset);
    const beforeBurst = await finishedMask(await getImage());
    await alt('keyDown', 1);
    await zoom(left + 180, childY, -35);
    await sleep(185);
    await zoom(left + 180, childY, -35);
    await alt('keyUp', 0);
    await sleep(140);
    assert.equal(await finishedMask(await getImage()), beforeBurst, 'deadline follows the last wheel sample');
    await sleep(260);
    const afterBurst = await finishedMask(await getImage('zoom-burst-finished'));
    assert.notEqual(afterBurst, beforeBurst);
    await sleep(340);
    assert.equal(await finishedMask(await getImage()), afterBurst, 'one finish per burst');

    await alt('keyDown', 1);
    await zoom(left + 180, childY, -2000);
    await alt('keyUp', 0);
    await sleep(390);
    const limit = await getImage('zoom-limit');
    await alt('keyDown', 1);
    await zoom(left + 180, childY, -150);
    await alt('keyUp', 0);
    await sleep(390);
    const unchangedLimit = await getImage();
    assert.equal(await finishedMask(unchangedLimit), await finishedMask(limit), 'clamped zoom does not emit');
    assert.equal(await zoomMask(unchangedLimit), await zoomMask(limit), 'clamped zoom does not change scale');
    assert.equal(await viewMask(unchangedLimit), await viewMask(limit));

    await command(reset);
    const beforeCancel = await finishedMask(await getImage());
    await alt('keyDown', 1);
    await zoom(left + 180, childY, -45);
    await alt('keyUp', 0);
    await command(reset);
    await sleep(370);
    assert.equal(await finishedMask(await getImage('replacement')), beforeCancel, 'replacing the view cancels pending zoom');
    await alt('keyDown', 1);
    await zoom(left + 180, childY, -45);
    await alt('keyUp', 0);
    await command(close);
    await sleep(370);
    const closed = await getImage('closed');
    assert.equal(await timelineGeometry(closed), null);
    assert.equal(await finishedMask(closed), beforeCancel, 'closing the component cancels pending zoom');
    await command(close);
    await command(reset);
    await command(center);
    const centered = (await timelineGeometry(await getImage('centered'))).clips[0];
    checkClose((centered[0] + centered[1]) / 2 - left, 240, 'center_frame centers frame 5');
    await command(show);
    const shown = (await timelineGeometry(await getImage('shown-range'))).clips[0];
    checkClose(shown[0] - left, 80, 'show_range makes frame 2 the first visible frame');

    await size(420, 700);
    await alignTimeline(20);
    const resized = await timelineGeometry(await getImage('resized'));
    assert.ok(resized.right - resized.left > 340 && resized.right - resized.left < 420, 'timeline follows viewport width');
    checkClose(resized.clips[0][0] - resized.left, 80, 'resize preserves the start and scale');

    const appEntryHeight = ['8195', '8197'].includes(new URL(url).port) ? 33 : 0;
    await size(620, 2100 + appEntryHeight);
    await cdp('Page.reload');
    await sleep(1200);
    const offsetY = 1880 + appEntryHeight;
    const undoY = 682 + appEntryHeight;
    const shuffleY = 2012 + appEntryHeight;
    const codeButtonY = 1334 + appEntryHeight;
    const key = async (name, code, virtualKey, modifiers = 0) => {
      const data = { key: name, code, windowsVirtualKeyCode: virtualKey, modifiers };
      await cdp('Input.dispatchKeyEvent', { ...data, type: 'keyDown' });
      await cdp('Input.dispatchKeyEvent', { ...data, type: 'keyUp' });
      await sleep(55);
    };
    const selectAll = async () => {
      const control = { key: 'Control', code: 'ControlLeft', windowsVirtualKeyCode: 17, location: 1 };
      await cdp('Input.dispatchKeyEvent', { ...control, type: 'keyDown', modifiers: 2 });
      await key('a', 'KeyA', 65, 2);
      await cdp('Input.dispatchKeyEvent', { ...control, type: 'keyUp', modifiers: 0 });
    };
    const clipboard = (verb, text = '') => js(`(() => {
      const clipboardData = new DataTransfer();
      clipboardData.setData("text", ${JSON.stringify(text)});
      const input = document.querySelector("canvas").previousElementSibling;
      input.dispatchEvent(new ClipboardEvent(${JSON.stringify(verb)}, { clipboardData, bubbles: true, cancelable: true }));
      return clipboardData.getData("text");
    })()`);
    const readOffset = async () => {
      await click(320, offsetY);
      await selectAll();
      const value = await clipboard('copy');
      await key('Escape', 'Escape', 27);
      return value;
    };
    assert.equal(await readOffset(), '2', 'Offset X is focusable');
    await click(320, offsetY);
    await selectAll();
    await clipboard('paste', '18');
    await sleep(120);
    await key('Enter', 'Enter', 13);
    assert.equal(await readOffset(), '18', 'Offset X retains text focus through model updates');
    await move(140, offsetY);
    await sleep(90);
    await getImage('offset-text');
    await move(310, offsetY);
    await press(310, offsetY);
    await move(337, offsetY, 1);
    await release(337, offsetY);
    await sleep(120);
    const dragged = await readOffset();
    assert.ok(dragged && Number.isFinite(Number(dragged)) && dragged !== '18', 'Offset drag commits a number');
    await move(140, offsetY);
    await sleep(90);
    await getImage('offset-drag');
    await click(196, undoY);
    assert.equal(await readOffset(), '18', 'Undo restores the pre-drag Offset');
    await click(196, undoY);
    assert.equal(await readOffset(), '2', 'Undo restores the pre-text Offset');

    const numeric = image => textMask(image, 280, shuffleY - 7, 36, 15);
    const ten = await numeric(await getImage('shuffle-10'));
    await click(265, shuffleY);
    const seventeen = await numeric(await getImage('shuffle-17'));
    assert.notEqual(seventeen, ten);
    await click(196, undoY);
    assert.equal(await numeric(await getImage('shuffle-undo-10')), ten);
    await click(310, undoY);
    assert.equal(await numeric(await getImage('shuffle-redo-17')), seventeen);
    if (visualFixes) {
      const popup = image => pixels(image, `
        const color = [239,240,243];
        const editor = span(1500, (r,g,b) => r===239 && g===240 && b===243).at(-1);
        if (!editor || editor[1]-editor[0] < 50) return null;
        const [left,right] = editor;
        if (!same(left-2,1500,[252,252,253]) || !same(right+2,1500,[252,252,253])) return null;
        let top = 1500, bottom = 1500;
        while (top > 0 && same(right-20,top-1,color)) top--;
        while (bottom < bitmap.height-1 && same(right-20,bottom,color)) bottom++;
        return {left,right,top,bottom};
      `);
      await click(430, codeButtonY);
      const wide = await popup(await getImage('code-popup-wide'));
      assert.ok(wide, 'the popup exposes its editing surface');
      assert.equal(wide.right - wide.left, 252, '264px popup leaves 6px on both sides');
      assert.equal(wide.bottom - wide.top, 240, 'the editor fits the popup vertically');
      await click(wide.right-20, wide.top+25);
      await selectAll();
      const committed = await clipboard('copy');
      assert.match(committed, /Layer expression/u, 'the far side of the widened editor takes focus');
      await clipboard('paste', Array.from({length:34}, (_, i) => `Line ${i+1} from the popup`).join('\n'));
      await sleep(125);
      const control = { key: 'Control', code: 'ControlLeft', windowsVirtualKeyCode: 17, location: 1 };
      await cdp('Input.dispatchKeyEvent', { ...control, type:'keyDown', modifiers: 2 });
      await key('Home', 'Home', 36, 2);
      await cdp('Input.dispatchKeyEvent', { ...control, type:'keyUp', modifiers: 0 });
      const mask = image => textMask(image, wide.left+8, wide.top+8, 169, 56);
      const top = await mask(await getImage());
      await wheel(wide.right-26, wide.top+110, 0, 345);
      await sleep(160);
      assert.notEqual(await mask(await getImage('code-popup-scrolled')), top, 'wheel scrolls the editor at its widened edge');
      await key('Escape', 'Escape', 27);
      await selectAll();
      assert.equal(await clipboard('copy'), committed, 'first Escape discards the draft without closing');
      await key('Escape', 'Escape', 27);
      await sleep(120);
      assert.equal(await popup(await getImage()), null, 'the next Escape closes the popup');

      await click(430, codeButtonY);
      await size(265, 2100 + appEntryHeight);
      await sleep(270);
      const narrow = await popup(await getImage('code-popup-narrow'));
      assert.ok(narrow);
      assert.equal(narrow.left, 12, 'the narrow card stays 6px from the viewport edge, with 6px internal padding');
      assert.equal(narrow.right - narrow.left, 241, 'the editor follows the clamped card width');
      await click(narrow.right-20, narrow.top+25);
      await selectAll();
      assert.equal(await clipboard('copy'), committed, 'the narrow editor is still clickable');
      await click(3, narrow.top+45);
      assert.equal(await popup(await getImage()), null, 'clicking outside the narrow card dismisses it');
      console.log('Spaced ruler labels/grid and wide/narrow Code popup, focus, wheel, Escape and outside dismissal passed');
    }
    assert.deepEqual(errors, [], 'no runtime errors');
    console.log('Ruler marks/host drag and Timeline clip/hit, pan, anchor, zoom settle/cancel, parent scroll, commands and resize passed');
    console.log('Complex Offset text/drag/Undo and numeric Shuffle Undo/Redo passed');
  }
  }
} finally {
  socket?.close();
  chrome.kill();
}
