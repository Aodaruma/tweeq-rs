import assert from 'node:assert/strict';
import { checkPaletteQuery } from './slint-app-tools-regression.mjs';

export async function checkAppShell(driver, { external, survey, trace }) {
  const { cdp, click, getImage, js, pixels, size, sleep, wheel } = driver;
  const snap = async name => { await sleep(110); return getImage(name); };
  const key = async (key, vk) => {
    const data = { key, code: key, windowsVirtualKeyCode: vk };
    await cdp('Input.dispatchKeyEvent', { ...data, type: 'keyDown' });
    await cdp('Input.dispatchKeyEvent', { ...data, type: 'keyUp' });
    await sleep(75);
  };
  const modifier = (type, key, vk, modifiers) => cdp('Input.dispatchKeyEvent', {
    type, key, code: `${key}Left`, windowsVirtualKeyCode: vk, modifiers, location: 1,
  });
  const escape = () => key('Escape', 27);
  const palette = async () => {
    await modifier('keyDown','Control',17,2);
    for (const type of ['keyDown','keyUp']) {
      await cdp('Input.dispatchKeyEvent', { type, key:'p', code:'KeyP', windowsVirtualKeyCode:80, modifiers:2 });
    }
    await modifier('keyUp','Control',17,0);
    await sleep(80);
  };
  const viewport = async () => js(`(() => {
    const {width,height} = document.querySelector("canvas").getBoundingClientRect();
    return {width,height};
  })()`);
  const rgb = (image, x, y) => pixels(image, `return pixel(${x},${y});`);
  const world = image => pixels(image, `
    let left=bitmap.width, right=-1, top=bitmap.height, bottom=-1;
    for (let y=38; y<bitmap.height-54; y++) for(let x=0; x<bitmap.width; x++) {
      if (same(x,y,[57,163,123])) {
        left=Math.min(left,x); right=Math.max(right,x);
        top=Math.min(top,y); bottom=Math.max(bottom,y);
      }
    }
    return right<left ? null : {left,right,top,bottom,width:right-left+1,height:bottom-top+1};
  `);
  const closeTo = (actual, expected, message) =>
    assert.ok(Math.abs(actual-expected) <= 2, `${message}: ${actual} vs ${expected}`);
  const { width, height } = await viewport();
  const status = (image, low, high, y = Math.round(height)-36) => pixels(image, `
    const points=[];
    for(let y=${y};y<${y+19};y++) for(let x=${low};x<${high};x++)
      if(pixel(x,y)[0]<125) points.push((y-${y})*${high-low}+x-${low});
    return points;
  `);
  const hits = image => status(image, 16, 65, Math.round(height)-31);
  const middle = (type, x, y) => cdp('Input.dispatchMouseEvent', {
    type, x, y, button: 'middle', buttons: type === 'mouseReleased' ? 0 : 4,
    clickCount: type === 'mouseMoved' ? 0 : 1,
  });
  const hover = (x,y) => cdp('Input.dispatchMouseEvent', {type:'mouseMoved',x,y});

  if (!external) await key('F6', 117);
  const initial = await snap('initial');
  const first = await world(initial);
  assert.ok(first, 'app viewport and arbitrary child were drawn');
  closeTo(first.left, 102, 'initial world x');
  closeTo(first.top, 130, 'initial world y');
  closeTo(first.width, 96, 'initial world width');
  assert.deepEqual(await rgb(initial,20,100), [225,113,73], 'the overhanging child is visible inside');
  assert.notDeepEqual(await rgb(initial,12,100), [225,113,73], 'the overhanging child is clipped outside');
  const dotRgb = await rgb(initial,39,75);
  assert.notDeepEqual(dotRgb, await rgb(initial,44,75), 'the dot grid is drawn at its projected spacing');
  console.log('App viewport', { width, height, child: first });
  if (survey) return;

  await click(12,100);
  assert.deepEqual(await hits(await snap()), await hits(initial), 'clipped child does not receive pointer input');
  await click(22,100);
  assert.notDeepEqual(await hits(await snap()), await hits(initial), 'the visible half of the clipped child receives input');
  const start = external ? [246,205] : [130,149];
  await hover(...start);
  await middle('mousePressed', ...start);
  await middle('mouseMoved', start[0]+38, start[1]+24);
  const drag = await world(await snap('middle-preview'));
  closeTo(drag.left, first.left+38, 'middle-button horizontal preview');
  closeTo(drag.top, first.top+24, 'middle-button vertical preview');
  await middle('mouseReleased', start[0]+38, start[1]+24);
  assert.deepEqual(await world(await snap('middle-commit')), drag);

  await wheel(290,180,0,35);
  await sleep(350);
  const panned = await world(await snap('wheel-pan'));
  closeTo(panned.top, drag.top-35, 'regular wheel pans vertically');
  const px = Math.round((panned.left+panned.right)/2);
  const py = Math.round((panned.top+panned.bottom)/2);
  await modifier('keyDown','Alt',18,1);
  await wheel(px,py,0,-230,1);
  await modifier('keyUp','Alt',18,0);
  await sleep(340);
  const zoomImage = await snap('point-zoom');
  const zoom = await world(zoomImage);
  assert.ok(zoom.width > panned.width*1.8, 'Alt+wheel enlarges the real child');
  closeTo((zoom.left+zoom.right)/2, px, 'zoom preserves the pointer world x');
  closeTo((zoom.top+zoom.bottom)/2, py, 'zoom preserves the pointer world y');
  await click(zoom.right-12,py);
  assert.notDeepEqual(await hits(await snap('zoom-hit')), await hits(zoomImage), 'hit testing uses zoomed child geometry');

  await hover(380,250);
  await middle('mousePressed',380,250);
  await middle('mouseMoved',410,275);
  await escape();
  await middle('mouseReleased',410,275);
  assert.deepEqual(await world(await snap('cancelled')), zoom, 'Escape cancels a captured move without a late commit');
  await hover(380,250);
  await middle('mousePressed',380,250);
  await middle('mouseMoved',408,270);
  await key('F3',114);
  await middle('mouseReleased',410,275);
  const replaced = await snap('external-transform');
  const replacement = await world(replaced);
  closeTo(replacement.left, 18+(84-22)*1.5, 'external position replaces a preview');
  closeTo(replacement.width, 144, 'external scale is preserved');

  await js(`(() => {
    const canvas = document.querySelector("canvas");
    window.touchTrace = [];
    for (const type of ['pointerdown','pointerup','pointercancel','touchstart','touchend','touchcancel','mousedown','mouseup','click']) {
      canvas.addEventListener(type, e => window.touchTrace.push([type, e.pointerType || '',
        e.pointerId ?? [...(e.changedTouches ?? [])].map(t => t.identifier)]), true);
    }
  })()`);
  const touch = async (type, points) => {
    await cdp('Input.dispatchTouchEvent', {type,touchPoints:points.map(([x,y,id]) => ({x,y,id}))});
    await sleep(65);
  };
  const pivot = [Math.round((replacement.left+replacement.right)/2), Math.round((replacement.top+replacement.bottom)/2)];
  const fingers = (span, ids = [1,2]) => [[pivot[0]-span,pivot[1],ids[0]], [pivot[0]+span,pivot[1],ids[1]]];
  const startOnChild = async (ids) => {
    const points = fingers(32, ids);
    await touch('touchStart', points.slice(0,1));
    await touch('touchStart', points);
  };
  const originalHits = await hits(replaced);
  const saveMask = image => status(image, 72, 126, Math.round(height)-31);
  const cancelMask = image => status(image, 132, 211, Math.round(height)-31);
  const lifted = () => js(`window.touchTrace.filter(([type]) => type === 'touchend').map(([, , ids]) => ids[0])`);
  await startOnChild([1,2]);
  const joined = await snap();
  if (trace) console.log('Touch events through second contact:', await js('window.touchTrace'));
  assert.deepEqual(await hits(joined), originalHits, 'second contact cancels the child press before Slint emits its release');
  await touch('touchMove', fingers(46));
  await touch('touchMove', fingers(64));
  const pinched = await world(await snap('touch-pinch'));
  await touch('touchEnd', [fingers(64)[0]]);
  const firstLift = await snap();
  assert.notDeepEqual(await saveMask(firstLift), await saveMask(replaced), 'first lift commits the pinch');
  await touch('touchEnd', []);
  assert.ok(pinched && pinched.width > replacement.width*1.2, 'two-finger browser input produces a Slint pinch');
  const committed = await snap();
  assert.deepEqual(await world(committed), pinched, 'Slint pinch completes normally');
  assert.deepEqual(await saveMask(committed), await saveMask(firstLift), 'last lift does not commit again');
  assert.deepEqual(await hits(committed), originalHits, 'first-then-second lift and browser compatibility mouse do not click');
  assert.deepEqual(await lifted(), [1,2], 'Chrome lifted the first contact before the second');

  const reverse = [2,1];
  await startOnChild(reverse);
  await touch('touchMove', fingers(46, reverse));
  await touch('touchMove', fingers(64, reverse));
  assert.notDeepEqual(await world(await snap()), pinched, 'a second pinch has a visible preview');
  await touch('touchEnd', [fingers(64, reverse)[1]]);
  await touch('touchEnd', []);
  const reverseCommit = await snap();
  assert.deepEqual(await hits(reverseCommit), originalHits, 'second-then-first lift does not click');
  assert.notDeepEqual(await saveMask(reverseCommit), await saveMask(committed), 'reverse lift commits too');
  assert.deepEqual(await lifted(), [1,2,1,2], 'Chrome lifted the second contact before the first on the next pinch');

  await startOnChild([1,2]);
  await touch('touchMove', fingers(46));
  await touch('touchMove', fingers(64));
  assert.notDeepEqual(await world(await snap()), await world(reverseCommit), 'cancelled pinch has a visible preview');
  await touch('touchCancel', []);
  const cancelled = await snap('pinch-cancelled');
  assert.deepEqual(await world(cancelled), await world(reverseCommit), 'touch cancellation restores the previous transform');
  assert.deepEqual(await saveMask(cancelled), await saveMask(reverseCommit), 'cancel does not save');
  assert.notDeepEqual(await cancelMask(cancelled), await cancelMask(reverseCommit), 'cancel is reported');
  assert.deepEqual(await hits(cancelled), originalHits, 'cancel does not activate its child');

  for (const [name, code, expected] of [
    ['Escape', 27, await world(reverseCommit)],
    ['F3', 114, replacement],
  ]) {
    await startOnChild([1,2]);
    await touch('touchMove', fingers(46));
    await touch('touchMove', fingers(64));
    await key(name, code);
    await touch('touchMove', fingers(69));
    await touch('touchEnd', []);
    const after = await snap();
    assert.deepEqual(await world(after), expected, `${name} overrides the pinch without a late commit`);
    assert.deepEqual(await saveMask(after), await saveMask(reverseCommit));
    assert.deepEqual(await hits(after), originalHits);
  }

  const tap = [[pivot[0],pivot[1],1]];
  await startOnChild([1,2]);
  await touch('touchEnd', [fingers(32)[1]]);
  await touch('touchEnd', []);
  assert.deepEqual(await hits(await snap()), originalHits, 'two fingers below the pinch threshold do not click');
  await touch('touchStart', tap);
  await touch('touchCancel', []);
  assert.deepEqual(await hits(await snap()), originalHits, 'cancelled single contact does not click');
  await js(`(() => {
    const canvas = document.querySelector("canvas");
    for (const type of ['mousedown','mouseup','click'])
      canvas.dispatchEvent(new MouseEvent(type, {bubbles:true, clientX:${pivot[0]}, clientY:${pivot[1]}}));
  })()`);
  assert.deepEqual(await hits(await snap()), originalHits, 'compatibility mouse events alone cannot click the child');
  if (trace) console.log('Touch/lift/compatibility sequence:', await js('window.touchTrace'));
  await touch('touchStart', tap);
  await touch('touchEnd', []);
  const tapped = await hits(await snap());
  assert.notDeepEqual(tapped, originalHits, 'single tap still activates the child');
  await key('Enter',13);
  const keyboardHit = await hits(await snap());
  assert.notDeepEqual(keyboardHit, tapped, 'tap still focuses the child for keyboard activation');
  await click(...pivot);
  assert.notDeepEqual(await hits(await snap()), keyboardHit, 'real mouse still activates the child');

  await key('F2',113);
  assert.deepEqual(await rgb(await snap('dark'), 29,58), [33,35,42]);
  await key('F2',113);
  const menuX = Math.round(width - 8 - (external ? 176 * .25 : 235 * .5));
  await click(menuX,19);
  const isPaletteOpen = async () => {
    const x = Math.round((width-400)/2)+4;
    const y = Math.round(height*0.2)+24;
    return (await rgb(await snap(),x,y)).join(',') === '252,252,253';
  };
  await palette();
  assert.equal(await isPaletteOpen(), false, 'title popover takes priority over the palette shortcut');
  await click(width-80,62);
  await palette();
  assert.equal(await isPaletteOpen(), false, 'topmost modal takes priority over the palette shortcut');
  await snap('top-modal');
  await escape();
  await palette();
  assert.equal(await isPaletteOpen(), true, 'palette opens again when no overlay is active');
  await escape();

  await size(338,305);
  await snap('narrow');
  assert.equal((await viewport()).width, 338);
  for (const light of [true, false]) {
    if (!light) await key('F2',113);
    await palette();
    await checkPaletteQuery(driver, { text:'inspect', light });
    await escape();
  }
  console.log('ZUI measurements', {
    middle: [drag.left-first.left, drag.top-first.top],
    wheelY: panned.top-drag.top,
    pivot: [px,py],
    zoomedSize: [zoom.width,zoom.height],
    pinchedSize: [pinched.width,pinched.height],
  });
  console.log('App shell, transformed hit/clip, both pan routes, anchored zoom, cancellation, touch pinch and overlay priority passed');
}
