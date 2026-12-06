import assert from 'node:assert/strict';

export async function checkPaletteQuery(driver, { text, light = true, scroll = false }) {
  const { cdp, click, getImage, js, pixels, sleep, wheel } = driver;
  const snap = async name => { await sleep(90); return getImage(name); };
  const { width, height } = await js(`(() => {
    const {width,height} = document.querySelector("canvas").getBoundingClientRect();
    return {width,height};
  })()`);
  const card = Math.min(400, width - 16);
  const x = Math.round((width - card) / 2);
  const y = Math.round(Math.min(height * 0.2, Math.max(0, height - 110)));
  const input = light ? [239,240,243] : [34,34,37];
  const accent = light ? [0,0,255] : [107,102,255];
  const bands = (image, l, r, t, b, predicate) => pixels(image, `
    const rows = [];
    for (let y=${y+t}; y<${y+b}; y++) {
      const cols=[];
      for (let x=${x+l}; x<${x+r}; x++) if (${predicate}) cols.push(x-${x});
      if(cols.length) rows.push([y-${y}, cols]);
    }
    return rows;
  `);
  const ink = light ? 'pixel(x,y)[0]<150' : 'pixel(x,y)[0]>135';
  const queryInk = image => bands(image, 38, 180, 0, 48, ink);
  const selectAll = async () => {
    const ctrl = { key:'Control', code:'ControlLeft', windowsVirtualKeyCode:17, location:1 };
    const a = { key:'a', code:'KeyA', windowsVirtualKeyCode:65, modifiers:2 };
    await cdp('Input.dispatchKeyEvent', { ...ctrl, type:'keyDown', modifiers:2 });
    await cdp('Input.dispatchKeyEvent', { ...a, type:'keyDown' });
    await cdp('Input.dispatchKeyEvent', { ...a, type:'keyUp' });
    await cdp('Input.dispatchKeyEvent', { ...ctrl, type:'keyUp' });
  };
  const initial = await snap(`palette-query-${light ? 'light' : 'dark'}-empty`);
  assert.equal(await js(`document.querySelector("canvas").getBoundingClientRect().top`), 0,
    'focusing the query after resizing does not scroll the canvas out of view');
  assert.ok(await pixels(initial, `return same(${x+card-20},${y+24},${JSON.stringify(input)});`), 'query background is in its own row');
  const placeholder = await queryInk(initial);
  assert.ok(placeholder.length >= 7 && placeholder[0][0] > 6 && placeholder.at(-1)[0] < 42, 'placeholder is centered in the 48px query row');
  assert.ok((await bands(initial, 16, 130, 48, 70, ink)).length >= 7, 'Recent Actions is below the placeholder');
  assert.ok(await pixels(initial, `return same(${x+13},${y+85},${JSON.stringify(accent)});`), 'first recent result is below its heading');

  await click(x+72,y+24);
  assert.ok(await js(`document.activeElement === document.querySelector("canvas").previousElementSibling`), 'pointer focuses the query IME input');
  await cdp('Input.insertText', { text });
  const typed = await snap(`palette-query-${light ? 'light' : 'dark'}-typed`);
  const letters = await queryInk(typed);
  assert.ok(letters.length >= 7 && letters[0][0] > 6 && letters.at(-1)[0] < 42, 'typed text stays within the query row');
  assert.notDeepEqual(letters, placeholder);
  assert.ok(await pixels(typed, `return same(${x+13},${y+62},${JSON.stringify(accent)});`), 'first match starts directly below the query');

  await selectAll();
  const selected = await snap();
  assert.ok((await bands(selected, 34, 86, 0, 48, `same(x,y,${JSON.stringify(accent)})`)).length >= 10,
    'selection is drawn inside the query row');
  if (scroll) {
    const results = image => bands(image, 15, 160, 48, Math.min(108, Math.floor(height)-y), ink);
    await wheel(x+130,y+70,0,160);
    const scrolled = await snap('palette-query-list-scrolled');
    assert.ok(JSON.stringify(await results(scrolled)) !== JSON.stringify(await results(selected)), 'only the result list scrolls');
    assert.deepEqual(await queryInk(scrolled), await queryInk(selected), 'selected query remains fixed while results scroll');
  }
  await cdp('Input.dispatchKeyEvent', { type:'keyDown', key:'Backspace', code:'Backspace', windowsVirtualKeyCode:8 });
  await cdp('Input.dispatchKeyEvent', { type:'keyUp', key:'Backspace', code:'Backspace', windowsVirtualKeyCode:8 });
  const cleared = await snap();
  assert.deepEqual(await queryInk(cleared), placeholder, 'clearing returns the placeholder to the same row');
  assert.ok(await pixels(cleared, `return same(${x+13},${y+85},${JSON.stringify(accent)});`), 'clearing restores the recent results and resets their scroll');
  console.log('Palette query geometry', { width, height, x, y, card, query: 48, light, text, scroll });
}

export async function checkAppTools(driver, { external, survey, floatingPadding, before: oldPadding, paletteQuery }) {
  const { cdp, click, getImage, js, move, pixels, press, release, size, sleep, wheel } = driver;
  const snap = async name => { await sleep(105); return getImage(name); };
  const keyEvent = (type, key, code, vk, modifiers = 0, autoRepeat = false) =>
    cdp('Input.dispatchKeyEvent', {
      type, key, code, windowsVirtualKeyCode: vk, modifiers, autoRepeat,
      location: code === 'ControlLeft' || code === 'MetaLeft' ? 1 : 0,
    });
  const key = async (key, vk, repeat = false) => {
    await keyEvent('keyDown', key, key, vk, 0, repeat);
    await keyEvent('keyUp', key, key, vk);
    await sleep(75);
  };
  const shortcut = async (meta = false) => {
    const [name, vk, mod] = meta ? ['Meta', 91, 4] : ['Control', 17, 2];
    await keyEvent('keyDown', name, name + 'Left', vk, mod);
    await keyEvent('keyDown', 'p', 'KeyP', 80, mod);
    await keyEvent('keyUp', 'p', 'KeyP', 80, mod);
    await keyEvent('keyUp', name, name + 'Left', vk);
    await sleep(100);
  };
  const escape = () => key('Escape', 27);
  const enter = (repeat = false) => key('Enter', 13, repeat);
  const clipboard = async text => {
    await js(`(() => {
      const data = new DataTransfer();
      data.setData("text", ${JSON.stringify(text)});
      document.querySelector("canvas").previousElementSibling.dispatchEvent(
        new ClipboardEvent("paste", {clipboardData:data,bubbles:true,cancelable:true}));
    })()`);
    await sleep(120);
  };
  const compose = (type, data) => js(`document.activeElement.dispatchEvent(
    new CompositionEvent(${JSON.stringify(type)}, {data:${JSON.stringify(data)},bubbles:true,cancelable:true}))`);
  const canvas = async () => js(`(() => {
    const {width,height} = document.querySelector("canvas").getBoundingClientRect();
    return {width,height};
  })()`);
  const accent = (image, x, y) => pixels(image, `const [r,g,b]=pixel(${x},${y}); return r<65 && g<65 && b>220;`);
  const surface = (image, x, y) => pixels(image, `return same(${x},${y},[252,252,253]);`);
  const mask = (image, x, y, width, height) => pixels(image, `
    const bits=[];
    for(let y=${y};y<${y+height};y++) for(let x=${x};x<${x+width};x++)
      if(pixel(x,y)[0]<110) bits.push((y-${y})*${width}+x-${x});
    return bits;
  `);

  if (paletteQuery) {
    await size(338,280);
    await sleep(150);
    await shortcut();
    await checkPaletteQuery(driver, { text:'view', scroll:true });
    await escape();
    return;
  }
  const viewport = await canvas();
  if (!external) { await wheel(45, 520, 0, 6000); await sleep(300); }
  const entriesImage = await snap('entries');
  const entries = external ? { pane: [100, 47], palette: [100, 79], dialog: [100, 110] }
    : await pixels(entriesImage, `
      let y = bitmap.height-71;
      const buttons = () => span(y, (r,g,b) => r<65 && g<65 && b>220)
        .filter(([a,b])=>b-a>35).map(([a,b])=>Math.round((a+b)/2));
      while(y>2 && buttons().length!==3) y--;
      const [pane,palette] = buttons();
      return {pane:[pane,y-5],palette:[palette,y-5]};
    `);
  assert.ok(entries.pane[0] && entries.palette[0], 'app tools buttons are visible');
  if (!external) await click(...entries.pane);
  const paneImage = await snap('floating-400');
  const paneX = viewport.width - 400;
  assert.ok(await surface(paneImage, paneX+8, 135), 'floating body starts at the right 400px');
  assert.equal(await surface(paneImage, paneX-4, 135), false);
  assert.ok(await surface(paneImage, paneX+60, 26), 'the title starts just below its 24px inset');
  assert.ok(await surface(paneImage, viewport.width-22, 418), 'floating frame reaches the 400px bottom');
  console.log('Floating', { x: paneX, y: 24, width: 400, height: 400 });
  if (floatingPadding) {
    const right = viewport.width;
    const frameLeft = right-160;
    const y = 88;
    await move(paneX+4,210); await press(paneX+4,210);
    await move(frameLeft+4,210,1); await release(frameLeft+4,210);
    const still = async name => { await move(frameLeft-30, 185); return snap(name); };
    const narrowed = await still('width-160');
    assert.ok(await surface(narrowed, frameLeft+8, 180));
    assert.equal(await surface(narrowed, frameLeft-3, 180), false);
    const label = image => pixels(image, `
      const bits = [];
      for(let y=81;y<96;y++) for(let x=${right-89};x<${right-35};x++) {
        const value=pixel(x,y)[0];
        if (${external ? 'value>200' : 'value<100'}) bits.push((y-81)*54+x-${right-89});
      }
      return bits;
    `);
    const outside = [frameLeft-2,y];
    const padding = [right-7,y];
    const inside = [right-21,y];
    const a = await label(narrowed);
    await click(...outside);
    assert.deepEqual(await label(await still()),a,'outside the frame cannot hit its child');
    await click(...padding);
    const b = await label(await still('after-padding-click'));
    assert.equal(await surface(narrowed,...padding), !oldPadding, 'padding pixels show the frame surface');
    if (oldPadding) assert.notDeepEqual(b,a,'old host leaks the timeline hit into its padding');
    else assert.deepEqual(b,a,'the host padding does not hit the timeline');
    await click(...inside);
    const c = await label(await still('after-inside-click'));
    assert.notDeepEqual(c,b,'the clipped timeline child is still clickable inside');
    await click(...outside);
    assert.deepEqual(await label(await still()),c);
    console.log('160px frame', { left: frameLeft, outside, padding, inside, paddingHit: oldPadding });
    return;
  }
  if (!external && !survey) {
    const footer = image => mask(image, 70, Math.round(viewport.height)-106, 140, 65);
    await wheel(paneX+35, 185, 0, -412);
    assert.deepEqual(await footer(await snap()), await footer(paneImage), 'the pane does not scroll the gallery behind it');
  }
  await click(...entries.pane);
  await click(...entries.palette);
  const paletteImage = await snap('palette-recent');
  const px = Math.round((viewport.width - 400) / 2);
  const py = Math.round(viewport.height * 0.2);
  const paletteOpen = image => surface(image, px+4, py+25);
  const firstRow = py+48+22+14;
  const selection = (image, index, origin = firstRow) => accent(image, px+14, origin+index*32);
  assert.ok(await paletteOpen(paletteImage), 'centered 400px palette at 20vh is visible');
  assert.ok(await selection(paletteImage, 0), 'the first recent action is selected below the 48px search');
  console.log('Palette', { x: px, y: py, width: 400, search: 48 });
  if (survey) return;

  const isOpen = async () => assert.ok(await paletteOpen(await snap()), 'palette stays open');
  const isClosed = async () => assert.equal(await paletteOpen(await snap()), false, 'palette has dismissed');
  await key('ArrowUp', 38);
  assert.ok(await selection(await snap('palette-wrap'), 2), 'Up wraps to the last action');
  await key('ArrowDown', 40);
  assert.ok(await selection(await snap(), 0), 'Down wraps back to the first action');
  await move(px+45, firstRow+32);
  assert.ok(await selection(await snap(), 1), 'hover changes the active action');
  await enter(true);
  await isOpen();
  await escape();
  await isClosed();
  await enter();
  await isOpen(); // Enter activates the focus-restored opener.

  await clipboard('zzz-no-such-command');
  await enter();
  await isOpen();
  await escape();
  await isClosed();
  await shortcut();
  await isOpen();
  const beforeCompose = await snap();
  await compose('compositionupdate', '仮');
  const preedit = await snap('palette-ime');
  assert.notDeepEqual(await mask(preedit, px+38, py+8, 100, 32),
    await mask(beforeCompose, px+38, py+8, 100, 32), 'IME preedit replaces the placeholder inside the query');
  assert.deepEqual(await mask(preedit, px+14, py+48, 130, 22),
    await mask(beforeCompose, px+14, py+48, 130, 22), 'IME preedit does not draw over Recent Actions');
  await enter();
  await isOpen();
  await escape();
  await isOpen();
  await compose('compositionend', '');
  await sleep(125);
  await clipboard('spv');
  assert.ok(await selection(await snap('palette-fuzzy'), 0, py+62), 'fuzzy result appears without the recent header');
  await keyEvent('keyDown', 'Enter', 'Enter', 13);
  await keyEvent('keyDown', 'Enter', 'Enter', 13, 0, true);
  await keyEvent('keyUp', 'Enter', 'Enter', 13);
  // The external split action attempts a reentrant show.
  await isClosed();
  await snap('palette-call-count');
  await shortcut();
  assert.ok(await selection(await snap('palette-reordered'), 0));
  await clipboard('view');
  if (external) {
    await size(640, 280);
    await sleep(130);
    const shortCanvas = await canvas();
    const shortTop = Math.round(shortCanvas.height * 0.2);
    await key('ArrowUp', 38);
    assert.ok(await accent(await snap('palette-scroll'), px+14, 256), `last row was scrolled into view (top ${shortTop})`);
    await size(640, 540);
  }
  await click(18, py+200);
  await isClosed();

  if (!external) return;
  await click(70, 252);
  await shortcut();
  await isClosed();
  await click(...entries.dialog);
  await shortcut();
  await isClosed();
  await escape();
  await shortcut(true);
  await isOpen();
  await escape();

  await click(...entries.pane);
  const clipLabel = image => pixels(image, `
    const lit=[];
    for(let y=79;y<96;y++) for(let x=${paneX+54};x<${paneX+140};x++)
      if(pixel(x,y)[0]>180) lit.push((y-79)*86+x-${paneX+54});
    return lit;
  `);
  await click(paneX+90, 88);
  await move(paneX-8, 145);
  const before = await snap('floating-before-resize');
  assert.notDeepEqual(await clipLabel(before), await clipLabel(paneImage), 'arbitrary timeline child receives the hit');
  const counter = image => mask(image, 13, 146, 160, 23);
  const drag = async (x, y, toX, toY) => {
    await move(x,y); await press(x,y); await move(toX,toY,1); await release(toX,toY); await sleep(100);
  };
  await move(paneX+4, 418);
  await press(paneX+4, 418);
  await move(paneX+40, 448, 1);
  assert.equal(await surface(await snap('floating-corner-preview'), paneX+11, 145), false);
  await escape();
  const cancelled = await snap('floating-cancelled');
  assert.ok(await surface(cancelled, paneX+11, 145));
  assert.notDeepEqual(await counter(cancelled), await counter(before));
  await release(paneX+40, 448);
  assert.deepEqual(await counter(await snap()), await counter(cancelled), 'release after cancel does not finish the same operation');

  const touch = (type, points) => cdp('Input.dispatchTouchEvent', {type,touchPoints:points});
  await touch('touchStart', [{x:paneX+4,y:215}]);
  await touch('touchMove', [{x:paneX+39,y:215}]);
  await touch('touchCancel', []);
  const lostCapture = await snap('floating-capture-loss');
  assert.ok(await surface(lostCapture, paneX+11, 145));
  assert.notDeepEqual(await counter(lostCapture), await counter(cancelled), 'touch capture loss cancels the active operation');

  await drag(paneX+4, 210, viewport.width-65, 210);
  const minimized = await snap('floating-minimized');
  assert.ok(await accent(minimized, viewport.width-6, 200));
  assert.equal(await surface(minimized, paneX+10, 145), false);
  await key(' ', 32);
  await enter();
  const restored = await snap('floating-restored');
  assert.ok(await surface(restored, paneX+10, 145), 'keyboard restore recovers the saved 400px width');
  assert.deepEqual(await clipLabel(restored), await clipLabel(before), 'the minimized child keeps its state without receiving keys');

  await size(295, 265);
  assert.ok(await surface(await snap('floating-shrink-clamped'), 75, 180));
  await size(640, 540);
  assert.ok(await surface(await snap('floating-enlarged'), paneX+11, 145));
  await drag(paneX+4, 210, 4, 210);
  assert.ok(await surface(await snap(), 8, 140), 'horizontal extent snaps within 12px of the edge');
  await drag(310, 418, 310, 531);
  assert.ok(await surface(await snap('floating-maximized'), 10, 530), 'second axis snaps to maximized');
  await move(6, 270);
  await press(6, 270);
  await move(60, 270, 1);
  await key('F4', 115);
  await release(60, 270);
  const replacement = await snap('floating-external-replacement');
  assert.ok(await surface(replacement, 50, 480), 'an external position replaces an active drag');
  assert.equal(await surface(replacement, 350, 480), false);
  await drag(235, 459, 634, 459);
  assert.ok(await surface(await snap(), 620, 480), 'the right handle can snap a left-anchored pane');
  await drag(320, 265, 320, 29);
  assert.ok(await surface(await snap('floating-all-edges'), 615, 35), 'the top handle can maximize a bottom-anchored pane');
  console.log('Palette filtering/wrap/hover/IME and floating capture/cancel/minimize/restore/snap passed');
}
