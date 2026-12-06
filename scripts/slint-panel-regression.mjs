import assert from 'node:assert/strict';

export async function checkPanels({ cdp, click, getImage, move, pixels, press, release, sleep, wheel, survey, galleryTail = 0 }) {
  const snapshot = async name => {
    await sleep(100);
    return getImage(name);
  };
  const measure = image => pixels(image, `
    const x = 70;
    const first = [238,244,250], second = [244,242,250];
    const firstRows = [], panelRows = [], tabRows = [];
    for (let y = 0; y < bitmap.height; y++) {
      if (same(x+2,y,first)) firstRows.push(y);
      if (same(x+303,y,[238,241,245])) panelRows.push(y);
      if (same(x+303,y,[246,247,250]) || same(x+303,y,[237,244,239])) tabRows.push(y);
    }
    return {x, split: firstRows[0], expand: panelRows[0], tabs: tabRows.at(-1)-103};
  `);
  const key = async (key, windowsVirtualKeyCode) => {
    const data = { key, code: key, windowsVirtualKeyCode };
    await cdp('Input.dispatchKeyEvent', { ...data, type: 'keyDown' });
    await cdp('Input.dispatchKeyEvent', { ...data, type: 'keyUp' });
    await sleep(90);
  };
  const drag = async (x, y, endX, endY) => {
    await move(x, y);
    await press(x, y);
    await move(endX, endY, 1);
    await release(endX, endY);
  };
  const status = (image, x, y, w, h) => pixels(image, `
    const ink = [];
    for (let y=${y}; y<${y+h}; y++) for (let x=${x}; x<${x+w}; x++)
      if (pixel(x,y)[0] < 100) ink.push((y-${y})*${w}+x-${x});
    return ink;
  `);
  const gap = (image, y) => pixels(image, `
    return span(${y}, (r,g,b) => r===217 && g===217 && b===224);
  `);
  const paneBands = (image, y) => pixels(image, `
    const first = span(${y}, (r,g,b) => r===238 && g===244 && b===250);
    const second = span(${y}, (r,g,b) => r===244 && g===242 && b===250);
    return [first[0],second[0]];
  `);
  const background = (image, x, y) => pixels(image, `return pixel(${x},${y});`);
  const controlCenters = (image, y) => pixels(image, `
    return span(${y}, (r,g,b) => r<40 && g<70 && b>215)
      .filter(([a,b]) => b-a > 22).map(([a,b]) => Math.floor((a+b)/2));
  `);

  await wheel(50, 525, 0, 4500);
  if (galleryTail) { await sleep(200); await wheel(50, 525, 0, -galleryTail); }
  const initial = await snapshot('initial');
  const { x, split, expand, tabs } = await measure(initial);
  console.log({ x, split, expand, tabs });
  assert.ok(split && expand && tabs, 'all panel examples are visible');
  if (survey) return;
  const [reset, fixed, narrow, vertical] = await controlCenters(initial, split - 27);
  assert.ok(vertical, 'split controls');
  const splitText = image => status(image, x, split-58, 325, 18);
  const panelText = image => status(image, x, expand-22, 325, 18);
  const tabText = image => status(image, x, tabs-31, 275, 24);
  const splitAt = (image, first, second) => paneBands(image, split+104).then(
    bands => assert.deepEqual(bands, [[x,x+first], [x+first+1,x+first+1+second]]),
  );
  const select = async button => {
    await click(button, split-19);
    await move(36, split);
  };
  await splitAt(initial, 200, 199);
  assert.deepEqual(await gap(initial, split+104), [[x+200,x+201]], '1px neutral divider');
  await move(x+200, split+90);
  const hovered = await snapshot('split-hover');
  const hoveredLine = await pixels(hovered, `
    return span(${split+104}, (r,g,b) => r===0 && g===0 && b===255);
  `);
  assert.deepEqual(hoveredLine, [[x+198,x+203]], '5px accent divider on hover');
  await drag(x+200, split+85, x+240, split+116);
  await move(36, split);
  const resized = await snapshot('split-60-percent');
  await splitAt(resized, 240, 159);
  assert.notDeepEqual(await splitText(resized), await splitText(initial), 'host receives resize result');

  await move(x+240, split+92);
  await press(x+240, split+92);
  await move(x+221, split+92, 1);
  await key('Escape', 27);
  await release(x+221, split+92);
  await move(36, split);
  const cancelled = await snapshot('split-cancelled');
  await splitAt(cancelled, 240, 159);
  assert.notDeepEqual(await splitText(cancelled), await splitText(resized), 'host receives cancellation');

  await select(fixed);
  await splitAt(await snapshot(), 209, 90);
  await drag(x+209, split+85, x+249, split+100);
  await move(36, split);
  const fixedSecond = await snapshot('split-fixed-second');
  await splitAt(fixedSecond, 249, 50);
  await select(narrow);
  const narrowed = await snapshot('split-narrow');
  await splitAt(narrowed, 40, 21);
  assert.deepEqual(await splitText(narrowed), await splitText(fixedSecond), 'fitting a narrow viewport never writes saved pixels');
  await select(narrow);
  await splitAt(await snapshot(), 249, 50);

  await select(vertical);
  const stacked = await snapshot('split-vertical');
  const separator = await pixels(stacked, `
    const x = ${x+160};
    for (let y=1; y<bitmap.height-1; y++)
      if (same(x,y,[217,217,224]) && same(x,y-1,[238,244,250]) && same(x,y+1,[244,242,250])) return y;
    return 0;
  `);
  assert.ok(separator, 'the stacked split has a one-pixel horizontal divider');
  await select(vertical);
  await select(reset);

  const preHit = await splitText(await snapshot());
  await click(x-5, split+40);
  await click(x+408, split+40);
  assert.deepEqual(await splitText(await snapshot()), preHit, 'overhanging children are not clickable');
  await click(x+15, split+40);
  const firstHit = await splitText(await snapshot());
  assert.notDeepEqual(firstHit, preHit, 'the visible part of the first child is clickable');
  await click(x+383, split+40);
  const bothHit = await snapshot('split-children');
  assert.notDeepEqual(await splitText(bothHit), firstHit, 'the visible part of the second child is clickable');
  const firstContent = image => status(image, x+10, split+6, 135, 18);
  const secondContent = image => status(image, x+211, split+6, 135, 18);
  await wheel(x+145, split+86, 0, 108);
  const firstScrolled = await snapshot('split-first-scrolled');
  assert.notDeepEqual(await firstContent(firstScrolled), await firstContent(bothHit));
  assert.deepEqual(await secondContent(firstScrolled), await secondContent(bothHit), 'first scroll leaves second pane alone');
  await wheel(x+345, split+86, 0, 108);
  const bothScrolled = await snapshot('split-both-scrolled');
  assert.deepEqual(await firstContent(bothScrolled), await firstContent(firstScrolled));
  assert.notDeepEqual(await secondContent(bothScrolled), await secondContent(firstScrolled), 'second scroll leaves first pane alone');

  const hoverAt = [x+24, expand+20];
  const persistentAt = [x+166, expand+20];
  const backgroundAt = [x+417, expand+81];
  const card = (image, dx) => background(image, x+dx, expand+44).then(([r]) => r > 248);
  await move(...hoverAt);
  const hoverOpen = await snapshot('expandable-hover-open');
  assert.equal(await card(hoverOpen, 16), true, 'hover opens the transient pane');
  await move(x+117, expand+61);
  const held = await snapshot();
  assert.equal(await card(held, 16), true, 'leaving the trigger for the card keeps it open');
  await click(x+55, expand+77);
  const hoverChild = await snapshot('expandable-child-hit');
  assert.notDeepEqual(await panelText(hoverChild), await panelText(hoverOpen));
  await click(...backgroundAt);
  const outside = await snapshot('expandable-outside');
  assert.equal(await card(outside, 16), false);
  assert.notDeepEqual(await panelText(outside), await panelText(hoverChild), 'outside click also activates the background button');
  await move(...hoverAt);
  assert.equal(await card(await snapshot(), 16), true);
  await key('Escape', 27);
  assert.equal(await card(await snapshot(), 16), false, 'Escape dismisses the transient pane');
  await move(x+300, expand+20);
  await move(...hoverAt);
  await click(...hoverAt);
  assert.equal(await card(await snapshot(), 16), false, 'the trigger closes a transient pane');

  await move(...persistentAt);
  assert.equal(await card(await snapshot(), 163), false, 'persistent pane does not open on hover');
  await click(...persistentAt);
  const persistent = await snapshot('expandable-persistent-open');
  assert.equal(await card(persistent, 163), true);
  await click(...backgroundAt);
  await key('Escape', 27);
  const persistentHeld = await snapshot('expandable-persistent-background');
  assert.equal(await card(persistentHeld, 163), true, 'persistent pane survives outside clicks and Escape');
  assert.notDeepEqual(await panelText(persistent), await panelText(persistentHeld));
  await click(...persistentAt);
  assert.equal(await card(await snapshot(), 163), false, 'explicit toggle closes persistent pane');

  const horizontalBodyY = tabs+36;
  const bodyIs = (image, horizontal, selected) => background(
    image, x+320, horizontal ? horizontalBodyY+44 : tabs+43,
  ).then(rgb => assert.deepEqual(rgb, selected === 'general' ? [246,247,250] : [237,244,239]));
  const general = await snapshot('tabs-horizontal');
  await bodyIs(general, true, 'general');
  const underline = await pixels(general, `
    let rows = 0;
    for (let y=${tabs+23}; y<=${tabs+30}; y++) if (same(${x+5},y,[28,32,36])) rows++;
    return rows;
  `);
  assert.equal(underline, 3, 'horizontal 3px selection underline');
  await click(x+92, tabs+12);
  await bodyIs(await snapshot(), true, 'general');
  const beforeHidden = await tabText(await snapshot());
  await click(x+165, horizontalBodyY+20);
  assert.deepEqual(await tabText(await snapshot()), beforeHidden, 'inactive Clip content is not clickable');
  await click(x+30, tabs+12);
  await key('ArrowRight', 39);
  const clips = await snapshot('tabs-switch-clips');
  await bodyIs(clips, true, 'clips');
  await click(x+180, horizontalBodyY+20);
  await key('ArrowLeft', 37);
  const bodyFocus = await snapshot('tabs-body-focus');
  await bodyIs(bodyFocus, true, 'clips');
  assert.notDeepEqual(await tabText(clips), await tabText(bodyFocus), 'host Clip button works while its tab is visible');
  const [toggleTabs] = await controlCenters(general, tabs-27);
  await click(toggleTabs, tabs-19);
  const verticalTab = await snapshot('tabs-vertical');
  await bodyIs(verticalTab, false, 'clips');
  assert.deepEqual(await background(verticalTab,x+1,tabs+69), [28,32,36], 'vertical 3px selection line');
  await click(x+42, tabs+69);
  await key('ArrowUp', 38);
  await bodyIs(await snapshot('tabs-vertical-keyboard'), false, 'general');
  console.log('PaneSplit geometry, capture/cancel, independent scroll and clipping; PaneExpandable hover/dismiss/hit; Tabs selection, keyboard scope and hidden content passed');
}
