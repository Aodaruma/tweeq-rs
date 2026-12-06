import assert from 'node:assert/strict';

export async function checkModals(driver, { survey, external, galleryTail = 0 }) {
  const { click, cdp, getImage, js, move, pixels, size, sleep, wheel } = driver;
  const snap = async name => { await sleep(110); return getImage(name); };
  const inspect = image => pixels(image, `
    let y = bitmap.height - ${external ? 40 : 36};
    const isAccent = (r,g,b) => r<65 && g<65 && b>220;
    while (y > 0 && span(y,isAccent).filter(([a,b])=>b-a>28).length < 4) y--;
    const buttons = span(y,isAccent).filter(([a,b])=>b-a>28).map(([a,b])=>Math.round((a+b)/2));
    return {y,buttons};
  `);
  const dispatchKey = (type, key, code, windowsVirtualKeyCode, modifiers = 0) =>
    cdp('Input.dispatchKeyEvent', {
      type, key, code, windowsVirtualKeyCode, modifiers, location: code.endsWith('Left') ? 1 : 0,
    });
  const down = (...args) => dispatchKey('keyDown', ...args);
  const up = (...args) => dispatchKey('keyUp', ...args);
  const ctrl = async (key, code, vk) => {
    await down('Control', 'ControlLeft', 17, 2);
    await down(key, code, vk, 2);
    await up(key, code, vk, 2);
    await up('Control', 'ControlLeft', 17);
    await sleep(85);
  };
  const key = async (key, vk, modifiers = 0) => {
    if (modifiers === 8) await down('Shift', 'ShiftLeft', 16, 8);
    await down(key, key, vk, modifiers);
    await up(key, key, vk, modifiers);
    if (modifiers === 8) await up('Shift', 'ShiftLeft', 16);
    await sleep(85);
  };
  const esc = () => key('Escape', 27);
  const enter = () => key('Enter', 13);
  const tab = (modifiers = 0) => key('Tab', 9, modifiers);
  const clipboard = (verb, text = '') => js(`(() => {
    const clipboardData = new DataTransfer();
    clipboardData.setData("text", ${JSON.stringify(text)});
    const input = document.querySelector("canvas").previousElementSibling;
    input.dispatchEvent(new ClipboardEvent(${JSON.stringify(verb)}, {clipboardData,bubbles:true,cancelable:true}));
    return clipboardData.getData("text");
  })()`);
  const selectAll = () => ctrl('a', 'KeyA', 65);
  const copyAll = async () => { await selectAll(); return clipboard('copy'); };
  const paste = async text => { await clipboard('paste', text); await sleep(105); };
  const compose = (type, data) => js(`document.activeElement.dispatchEvent(new CompositionEvent(
    ${JSON.stringify(type)}, {data:${JSON.stringify(data)},bubbles:true,cancelable:true}))`);
  const modalBox = (image, width) => pixels(image, `
    const x = (bitmap.width-${width})/2 + 3;
    const yEnd = bitmap.height - 22;
    const rows = [];
    for(let y=15;y<yEnd;y++) if(same(x,y,[252,252,253])) rows.push(y);
    if(!rows.length) return null;
    const y = rows[0];
    return rows.length > 80 ? {x:x-3,y:y-2,bottom:rows.at(-1)+3,width:${width}} : null;
  `);
  const mask = (image, x, y, width, height, threshold = 120) => pixels(image, `
    const bits=[];
    for(let y=${y};y<${y+height};y++) for(let x=${x};x<${x+width};x++)
      if(pixel(x,y)[0] < ${threshold}) bits.push((y-${y})*${width}+x-${x});
    return bits;
  `);

  if (!external) {
    await wheel(42,540,0,4700);
    await sleep(350);
    if (galleryTail) { await wheel(42, 540, 0, -galleryTail); await sleep(200); }
  }
  const initial = await snap('modal-entries');
  const entries = await inspect(initial);
  console.log('Dialog buttons', entries);
  assert.ok(entries.buttons.length >= 4, 'all dialog entry points are visible');
  const [plainTrigger, formTrigger, tabsTrigger, background] = entries.buttons;
  const shortcut = () => external ? ctrl('m', 'KeyM', 77) : key('F2', 113);
  const plainWidth = external ? 370 : 420;
  const formWidth = external ? 370 : 454;
  const tabsWidth = external ? 440 : 554;
  await click(plainTrigger, entries.y-4);
  const plainImage = await snap('plain-modal');
  const plain = await modalBox(plainImage, plainWidth);
  console.log('Plain dialog', plain);
  assert.ok(plain, 'plain modal opens over the host');
  if (survey) return;
  // This area is populated from the known layout of the gallery fixture, not
  // from instrumented state. Field assertions below read the rendered editor.
  const topRow = plain.y + 50;
  const firstChild = plain.x + 60;
  const dropdown = plain.x + plain.width - 70;
  const codeY = plain.y + (external ? 88 : 117);
  const codeX = plain.x + 29;
  const stillOpen = async () => assert.ok(await modalBox(await snap(), plainWidth));
  const closed = async () => assert.equal(await modalBox(await snap(), plainWidth), null);

  await esc();
  await closed();
  await click(background, entries.y-4);
  const backgroundClicked = await snap('modal-background-clicked');
  await shortcut();
  const baseline = await snap('modal-background-baseline');
  const status = image => external
    ? mask(image, 13, entries.y-46, 198, 23)
    : mask(image, 69, entries.y-65, 120, 20);
  assert.notDeepEqual(await status(backgroundClicked), await status(initial), 'the background button works while no modal is open');
  assert.notDeepEqual(await status(baseline), await status(backgroundClicked), 'the background shortcut works while no modal is open');
  await click(plainTrigger, entries.y-4);
  await shortcut();
  await click(external ? Math.max(background, plain.x+plain.width+12) : background, entries.y-4);
  const emphasized = await getImage('modal-outside-emphasis');
  assert.ok(await pixels(emphasized, `
    return [0,1,2,3].some(dx => pixel(${plain.x}+dx,${plain.y+38})[2] > 220
      && pixel(${plain.x}+dx,${plain.y+38})[0] < 125);
  `), 'an outside press emphasizes the dialog edge');
  await stillOpen();
  await esc();
  await closed();
  const afterBlocked = await snap('modal-background-blocked');
  assert.deepEqual(await status(afterBlocked), await status(baseline), 'background command/click stay unchanged');
  await enter();
  await stillOpen();

  await click(firstChild, topRow);
  await click(dropdown, topRow);
  const list = await snap('modal-dropdown-open');
  await esc();
  const dropdownClosed = await snap('modal-dropdown-closed');
  assert.ok(await modalBox(dropdownClosed, plainWidth));
  assert.notEqual(list, dropdownClosed, 'first Escape closes the dropdown alone');
  await esc();
  await closed();
  // The restored focus remains on the trigger, so Enter opens it again.
  await enter();
  await stillOpen();

  if (!external) {
    await click(plain.x+65, plain.y+81);
    const popover = await snap('modal-nested-popover');
    await esc();
    await stillOpen();
    const withoutPopover = await snap();
    const popoverContent = image => mask(image, plain.x+21, plain.y+105, 135, 45);
    assert.notDeepEqual(await popoverContent(popover), await popoverContent(withoutPopover));
    await esc();
    await closed();
    await enter();
    await stillOpen();
  }
  await click(codeX, codeY);
  const original = await copyAll();
  assert.match(original, /notes/iu);
  await paste('first');
  await enter();
  await paste('second');
  await compose('compositionupdate','仮');
  await esc();
  await stillOpen();
  await enter();
  await stillOpen();
  await compose('compositionend','確定');
  await sleep(130);
  assert.equal(await copyAll(), 'first\nsecond確定', 'Enter and synthetic IME are distinct from dialog Save');
  await snap('modal-code-ime');
  await esc();
  assert.equal(await copyAll(), original, 'first Escape cancels Code only');
  await esc();
  await closed();

  await click(formTrigger, entries.y-4);
  const form = await modalBox(await snap('modal-form'), formWidth);
  console.log('Form dialog', form);
  assert.ok(form);
  const name = [form.x+145, form.y+(external ? 82 : 116)];
  const readName = async () => { await click(...name); return copyAll(); };
  const editName = async text => { await click(...name); await selectAll(); await paste(text); };
  const accept = [form.x+form.width-75, form.bottom-25];
  const cancel = [form.x+65, form.bottom-25];
  const openingName = await readName();
  assert.equal(openingName, external ? 'External A' : 'Layer A');
  await editName('First saved');
  const formCode = [form.x+155, form.y+167];
  const readFormCode = async () => { await click(...formCode); return copyAll(); };
  if (!external) {
    assert.match(await readFormCode(), /Layer A/u);
    await paste('Form line A\nForm line B');
    const preview = await snap('modal-form-live-preview');
    const banner = image => mask(image, 70, entries.y-40, 275, 19, 166);
    assert.notDeepEqual(await banner(preview), await banner(baseline), 'the host reflects live form edits');
  }
  await click(...accept);
  assert.equal(await modalBox(await snap('modal-form-saved'), formWidth), null);
  await enter();
  assert.equal(await readName(), 'First saved', 'Save keeps the changed form value');
  if (!external) assert.equal(await readFormCode(), 'Form line A\nForm line B', 'Save commits the focused Code draft');
  if (!external) {
    await editName('Field edit');
    await click(form.x+90, form.y+50);
    assert.equal(await readName(), 'First saved', 'field Undo restores the last field edit inside the dialog');
  }
  await editName('Discard me');
  await click(...cancel);
  await enter();
  assert.equal(await readName(), 'First saved', 'Cancel restores the opening snapshot');
  if (!external) {
    await click(form.x+form.width-92, form.y+50);
    assert.equal(await readName(), 'External 2');
    await editName('Discard after replacement');
    await click(...cancel);
    await enter();
    assert.equal(await readName(), 'External 2', 'Cancel cannot overwrite a replacement');
  }
  await click(...cancel);
  await click(tabsTrigger, entries.y-4);
  const schemaImage = await snap('modal-tabs-schema');
  const tabs = await modalBox(schemaImage, tabsWidth);
  assert.ok(tabs);
  const tabChild = [tabs.x+168, tabs.y+(external ? 53 : 62)];
  const tabBody = image => mask(image, tabs.x+140, tabs.y+45, 155, 28);
  const childStatus = image => external
    ? mask(image, 13, entries.y-46, 252, 23)
    : mask(image, 69, entries.y-65, 201, 20);
  const stateBeforeTab = await childStatus(schemaImage);
  await click(...tabChild);
  assert.deepEqual(await childStatus(await snap()), stateBeforeTab, 'hidden host child does not receive the click');
  await click(tabs.x+57, tabs.y+81);
  const custom = await snap('modal-tabs-custom');
  assert.notDeepEqual(await tabBody(custom), await tabBody(schemaImage));
  await click(...tabChild);
  await move(tabs.x+5, tabs.y+40);
  const focused = await snap('modal-tabs-child-focus');
  assert.notDeepEqual(await childStatus(focused), stateBeforeTab, 'the visible tab child receives the click');
  const childFocus = image => pixels(image, `
    return pixel(${tabs.x+(external ? 138 : 142)},${tabChild[1]});
  `);
  const ring = await childFocus(focused);
  assert.notDeepEqual(ring, await childFocus(custom), 'click focuses the host tab child');
  // Starting from the custom child, only the tab list and two footer buttons
  // are eligible in addition to the child itself. Each direction must wrap.
  const cycles = [];
  for (const modifiers of [0, 8]) {
    const order = [];
    for (let i = 0; i < 4; i++) {
      await tab(modifiers);
      const state = await snap(i === 3 ? `modal-tab-cycle-${modifiers}` : undefined);
      assert.ok(await modalBox(state, tabsWidth), 'Tab is confined to the modal');
      if (i === 3) {
        assert.deepEqual(await childFocus(state), ring, 'focus wraps to the host child');
      } else {
        assert.notDeepEqual(await childFocus(state), ring, 'the child loses focus to another dialog control');
        order.push(await pixels(state, `
          const row = ${tabs.bottom-24};
          return [${tabs.x+12},${tabs.x+Math.floor(tabs.width/2)+4}].map(x =>
            [0,1].map(dx => pixel(x+dx,row))
          );
        `));
      }
    }
    cycles.push(order);
  }
  assert.notDeepEqual(cycles[0], cycles[1], 'forward and backward visit distinct focus states');
  assert.deepEqual(cycles[0], cycles[1].reverse(), 'Shift+Tab reverses the focus order');
  const schemaTab = [tabs.x+57, tabs.y+52];
  await click(...schemaTab);
  await key('ArrowDown', 40);
  assert.deepEqual(await tabBody(await snap()), await tabBody(custom), 'Down selects the custom tab');
  await key('ArrowUp', 38);
  assert.deepEqual(await tabBody(await snap()), await tabBody(schemaImage), 'Up restores the schema tab');
  const tabName = [tabs.x+258, tabs.y+(external ? 50 : 84)];
  await click(...tabName);
  await selectAll();
  await paste('Kept when hidden');
  await click(tabs.x+57, tabs.y+81);
  await click(...schemaTab);
  await click(...tabName);
  assert.equal(await copyAll(), 'Kept when hidden', 'switching panes preserves the form under the schema tab');
  await esc();
  assert.equal(await modalBox(await snap('modal-tabs-closed'), tabsWidth), null);

  if (!external) {
    await click(plainTrigger, entries.y-4);
    await size(300,360);
    const narrowImage = await snap('modal-narrow');
    const narrow = await modalBox(narrowImage, 276);
    assert.ok(narrow && narrow.x === 12 && narrow.bottom < 331, JSON.stringify(narrow));
    await move(46,narrow.y+69);
    await wheel(46,narrow.y+69,0,175);
    const scrolled = await snap('modal-narrow-scrolled');
    assert.notDeepEqual(
      await mask(scrolled, 28,narrow.y+44,205,53),
      await mask(narrowImage, 28,narrow.y+44,205,53),
      'narrow dialog content actually scrolls',
    );
    await esc();
  }
  console.log('Modal, nested Escape, multiline/IME, the focus trap, background commands, form Save/Cancel and tabs passed');
}
