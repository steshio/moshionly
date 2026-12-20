'use strict';

// The tree: which Figma nodes become scenes (type `artboard`), frames and
// groups, how children are placed relative to them, and which nodes of a
// selection are converted.

const test = require('node:test');
const assert = require('node:assert/strict');
const { convertSelection } = require('../code.js');
const { page, frame, group, instance, section, rect, node, solid } = require('../fixtures/figma.js');

const convert = (selection) => convertSelection(selection, { fileKey: 'FILE' });
const byName = (result, name) => result.nodes.find((layer) => layer.name === name);

test('a frame on the canvas becomes an artboard at the same place', async () => {
  const card = frame({ name: 'Card', x: 400, y: -200, width: 300, height: 200 }, [
    rect({ name: 'Background', x: 0, y: 0, width: 300, height: 200 }),
    rect({ name: 'Badge', x: 240, y: 20, width: 40, height: 40, cornerRadius: 8 }),
  ]);
  page(card);
  const result = await convert([card]);

  assert.deepEqual(result.nodes[0], {
    id: card.id,
    type: 'artboard',
    name: 'Card',
    x: 400,
    y: -200,
    width: 300,
    height: 200,
    source_id: 'figma:FILE:' + card.id,
  });
  const badge = byName(result, 'Badge');
  assert.equal(badge.parent, card.id);
  assert.equal(badge.type, 'rect');
  assert.deepEqual([badge.x, badge.y, badge.width, badge.height], [240, 20, 40, 40]);
  assert.equal(badge.corner_radius, 8);
  assert.equal(result.nodes.length, 3);
  assert.deepEqual(result.notes, []);
});

test('frames inside frames become frames that clip', async () => {
  const inner = frame({ name: 'Inner', x: 20, y: 30, width: 100, height: 80, topLeftRadius: 4, topRightRadius: 4, bottomRightRadius: 0, bottomLeftRadius: 0 }, [
    rect({ name: 'Dot', x: 10, y: 10, width: 5, height: 5 }),
  ]);
  const outer = frame({ name: 'Outer', x: 0, y: 0, width: 400, height: 300 }, [inner]);
  page(outer);
  const result = await convert([outer]);
  const body = byName(result, 'Inner');
  assert.equal(body.type, 'frame');
  assert.equal(body.clip, undefined, 'a frame clips unless it says it does not');
  assert.deepEqual(body.corner_radius, [4, 4, 0, 0]);
  assert.deepEqual([body.x, body.y], [20, 30]);
  const dot = byName(result, 'Dot');
  assert.equal(dot.parent, inner.id);
  assert.deepEqual([dot.x, dot.y], [10, 10], 'children are placed inside their frame');
});

test('a frame that does not clip content says so', async () => {
  const inner = frame({ name: 'Open', x: 5, y: 5, width: 50, height: 50, clipsContent: false }, []);
  const outer = frame({ name: 'Outer', width: 100, height: 100 }, [inner]);
  page(outer);
  const result = await convert([outer]);
  assert.equal(byName(result, 'Open').type, 'frame');
  assert.equal(byName(result, 'Open').clip, false);
});

test('a frame with its own fill and stroke keeps both on the frame', async () => {
  const card = frame(
    {
      name: 'Card',
      x: 10,
      y: 10,
      width: 120,
      height: 90,
      cornerRadius: 12,
      fills: [solid(1, 0, 0)],
      strokes: [solid(0, 0, 1)],
      strokeWeight: 2,
    },
    [],
  );
  const screen = frame({ name: 'Screen', width: 300, height: 300 }, [card]);
  page(screen);
  const result = await convert([screen]);
  const body = byName(result, 'Card');
  assert.equal(body.type, 'frame');
  assert.equal(body.fill, '#FF0000');
  assert.equal(body.corner_radius, 12);
  assert.equal(body.stroke.paint, '#0000FF');
  assert.equal(body.stroke.width, 2);
});

test('frames nest to any depth, each one a frame inside the one above', async () => {
  const dot = rect({ name: 'Dot', x: 1, y: 2, width: 3, height: 3 });
  const third = frame({ name: 'Third', x: 30, y: 30, width: 40, height: 40 }, [dot]);
  const second = frame({ name: 'Second', x: 20, y: 20, width: 80, height: 80 }, [third]);
  const first = frame({ name: 'First', x: 10, y: 10, width: 160, height: 160 }, [second]);
  const screen = frame({ name: 'Screen', x: 0, y: 0, width: 400, height: 400 }, [first]);
  page(screen);
  const result = await convert([screen]);
  assert.deepEqual(
    result.nodes.map((layer) => [layer.name, layer.type, layer.parent]),
    [
      ['Screen', 'artboard', undefined],
      ['First', 'frame', screen.id],
      ['Second', 'frame', first.id],
      ['Third', 'frame', second.id],
      ['Dot', 'rect', third.id],
    ],
  );
  // Each frame is placed in the one it sits in.
  assert.deepEqual([byName(result, 'Third').x, byName(result, 'Third').y], [30, 30]);
  assert.deepEqual([byName(result, 'Dot').x, byName(result, 'Dot').y], [1, 2]);
  assert.deepEqual(result.notes, []);
});

test('a frame with three frames in it sends all three as frames, in order', async () => {
  const kids = ['One', 'Two', 'Three'].map((name, index) =>
    frame({ name, x: index * 110, y: 0, width: 100, height: 100, fills: [solid(0, index / 2, 0)] }, [
      rect({ name: name + ' dot', x: 5, y: 5, width: 10, height: 10 }),
    ]),
  );
  const row = frame({ name: 'Row', width: 340, height: 100 }, kids);
  page(row);
  const result = await convert([row]);
  const frames = result.nodes.filter((layer) => layer.type === 'frame');
  assert.deepEqual(
    frames.map((layer) => [layer.name, layer.parent, layer.x]),
    [
      ['One', row.id, 0],
      ['Two', row.id, 110],
      ['Three', row.id, 220],
    ],
  );
  assert.equal(result.nodes.filter((layer) => layer.type === 'group').length, 0, 'no frame comes over as a group');
  assert.equal(byName(result, 'Two dot').parent, kids[1].id);
});

test('a frame moved into another frame comes over as a frame, which the app keeps apart from a scene', async () => {
  // A scene of its own on the canvas, sent first.
  const inner = frame({ id: '9:1', name: 'Card', x: 20, y: 20, width: 50, height: 50 }, []);
  page(inner);
  const before = await convert([inner]);
  assert.equal(before.nodes[0].type, 'artboard');

  // Moved into another frame in Figma and sent again: a frame layer with the
  // same source, not an unrelated kind of layer that would be refused.
  const outer = frame({ name: 'Outer', width: 200, height: 200 }, [inner]);
  page(outer);
  const after = await convert([inner]);
  assert.equal(after.nodes[0].type, 'frame');
  assert.equal(after.nodes[0].parent, undefined);
  assert.equal(after.nodes[0].source_id, before.nodes[0].source_id);
});

test('groups and instances: groups stay plain, instances are frames like the ones they are', async () => {
  const icon = instance({ name: 'Icon', x: 50, y: 60, width: 24, height: 24 }, [
    rect({ name: 'Glyph', x: 2, y: 2, width: 20, height: 20 }),
  ]);
  const cluster = group({ name: 'Cluster', x: 10, y: 10, width: 100, height: 100 }, [icon]);
  const screen = frame({ name: 'Screen', width: 375, height: 812 }, [cluster]);
  page(screen);
  const result = await convert([screen]);
  assert.equal(byName(result, 'Cluster').type, 'group');
  assert.equal(byName(result, 'Cluster').clip, undefined);
  assert.equal(byName(result, 'Icon').type, 'frame');
  assert.equal(byName(result, 'Icon').clip, false, 'this instance does not clip');
  assert.deepEqual([byName(result, 'Icon').x, byName(result, 'Icon').y], [50, 60]);
  assert.equal(byName(result, 'Glyph').parent, icon.id);
});

test('a top-level frame with round corners keeps them on a frame inside the scene', async () => {
  const card = frame({ name: 'Card', x: 0, y: 0, width: 200, height: 100, cornerRadius: 16, opacity: 0.5 }, [
    rect({ name: 'Line', x: 0, y: 50, width: 200, height: 1 }),
  ]);
  page(card);
  const result = await convert([card]);
  const [board, body, line] = result.nodes;
  assert.equal(board.type, 'artboard');
  assert.equal(board.opacity, undefined, 'artboards cannot fade');
  assert.equal(body.type, 'frame');
  assert.equal(body.parent, board.id);
  assert.equal(body.id, card.id + '/frame');
  assert.equal(body.source_id, 'figma:FILE:' + card.id + '/frame');
  assert.deepEqual([body.x, body.y, body.width, body.height], [0, 0, 200, 100]);
  assert.equal(body.corner_radius, 16);
  assert.equal(body.opacity, 50);
  assert.equal(body.clip, undefined, 'clipping is the default for a frame');
  assert.equal(line.parent, body.id);
});

test('rotation is relative to the parent', async () => {
  const child = rect({ name: 'Child', x: 50, y: 0, width: 20, height: 10, rotation: 30 });
  const holder = group({ name: 'Holder', x: 100, y: 100, width: 100, height: 100, rotation: 45 }, [child]);
  const board = frame({ name: 'Board', width: 500, height: 500 }, [holder]);
  page(board);
  const result = await convert([board]);
  const placed = byName(result, 'Child');
  assert.equal(placed.rotation, 30);
  // Figma turns the child about its top-left corner, at (50, 0) in the
  // holder's turned coordinates, so its centre is at (50, 0) plus (10, 5)
  // turned by 30 degrees. Moshionly describes the unturned box around that
  // centre.
  const cos = Math.cos(Math.PI / 6);
  const sin = Math.sin(Math.PI / 6);
  const center = [50 + 10 * cos - 5 * sin, 10 * sin + 5 * cos];
  assert.deepEqual(
    [placed.x, placed.y, placed.width, placed.height],
    [+(center[0] - 10).toFixed(3), +(center[1] - 5).toFixed(3), 20, 10],
  );
  assert.equal(byName(result, 'Holder').rotation, 45);
});

test('loose layers on the canvas keep their canvas position', async () => {
  const loose = rect({ name: 'Loose', x: 12, y: 34, width: 56, height: 78 });
  page(loose);
  const result = await convert([loose]);
  assert.equal(result.nodes.length, 1);
  assert.equal(result.nodes[0].parent, undefined);
  assert.deepEqual([result.nodes[0].x, result.nodes[0].y], [12, 34]);
});

test('a nested frame selected on its own is a frame, not a scene', async () => {
  const inner = frame({ name: 'Inner', x: 20, y: 20, width: 50, height: 50 });
  const outer = frame({ name: 'Outer', width: 200, height: 200 }, [inner]);
  page(outer);
  const result = await convert([inner]);
  assert.equal(result.nodes[0].type, 'frame');
  assert.deepEqual([result.nodes[0].x, result.nodes[0].y], [20, 20]);
});

test('a selected layer inside another selected layer is sent once', async () => {
  const child = rect({ name: 'Child', width: 10, height: 10 });
  const parent = frame({ name: 'Parent', width: 100, height: 100 }, [child]);
  page(parent);
  const result = await convert([child, parent]);
  assert.deepEqual(
    result.nodes.map((layer) => layer.name),
    ['Parent', 'Child'],
  );
});

test('sections open up into the frames they hold, which become artboards', async () => {
  const first = frame({ name: 'First', x: 0, y: 0, width: 100, height: 100 });
  const second = frame({ name: 'Second', x: 200, y: 0, width: 100, height: 100 });
  const area = section({ name: 'Area', x: -50, y: -50, width: 500, height: 300 }, [first, second]);
  page(area);
  const result = await convert([area]);
  assert.deepEqual(
    result.nodes.map((layer) => [layer.name, layer.type, layer.x]),
    [
      ['First', 'artboard', -50],
      ['Second', 'artboard', 150],
    ],
  );
});

test('slices are not layers', async () => {
  const slice = node('SLICE', { name: 'Export area', width: 10, height: 10 });
  page(slice);
  const result = await convert([slice]);
  assert.deepEqual(result.nodes, []);
});

test('hidden and locked layers stay hidden and locked', async () => {
  const shy = rect({ name: 'Shy', width: 10, height: 10, visible: false, locked: true });
  const board = frame({ name: 'Board', width: 100, height: 100 }, [shy]);
  page(board);
  const result = await convert([board]);
  assert.equal(byName(result, 'Shy').hidden, true);
  assert.equal(byName(result, 'Shy').locked, true);
});

test('blend modes map onto Moshionly’s, and substitutes are noted', async () => {
  const dodge = rect({ name: 'Dodge', width: 10, height: 10, blendMode: 'LINEAR_DODGE' });
  const multiplied = rect({ name: 'Multiply', width: 10, height: 10, blendMode: 'MULTIPLY' });
  const board = frame({ name: 'Board', width: 100, height: 100 }, [dodge, multiplied]);
  page(board);
  const result = await convert([board]);
  assert.equal(byName(result, 'Multiply').blend_mode, 'multiply');
  assert.equal(byName(result, 'Dodge').blend_mode, 'screen');
  assert.equal(result.notes.length, 1);
  assert.equal(result.notes[0].layer_name, 'Dodge');
  assert.match(result.notes[0].message, /linear dodge/);
});

test('a turned top-level frame arrives upright, with a note', async () => {
  const board = frame({ name: 'Tilted', x: 0, y: 0, width: 100, height: 100, rotation: 10 });
  page(board);
  const result = await convert([board]);
  assert.equal(result.nodes[0].rotation, undefined);
  assert.match(result.notes[0].message, /upright/);
});

test('an auto layout frame with its first layer on top keeps that stacking', async () => {
  const avatars = (spec) =>
    frame(Object.assign({ name: 'Avatars', width: 100, height: 40, itemSpacing: -10 }, spec), [
      rect({ name: 'First', x: 0, width: 40, height: 40 }),
      rect({ name: 'Second', x: 30, width: 40, height: 40 }),
      rect({ name: 'Third', x: 60, width: 40, height: 40 }),
    ]);
  const firstOnTop = avatars({ layoutMode: 'HORIZONTAL', itemReverseZIndex: true });
  const plain = avatars({ name: 'Plain', layoutMode: 'NONE', itemReverseZIndex: true });
  const board = frame({ name: 'Board', width: 400, height: 400 }, [firstOnTop, plain]);
  page(board);
  const result = await convert([board]);
  const order = (holder) => result.nodes.filter((layer) => layer.parent === holder.id).map((layer) => layer.name);
  assert.deepEqual(order(firstOnTop), ['Third', 'Second', 'First'], 'drawn back to front');
  assert.deepEqual(order(plain), ['First', 'Second', 'Third'], 'Figma ignores the setting without auto layout');
});

test('a top-level frame that does not clip gets a note when something sticks out of it', async () => {
  const notesFor = async (clipsContent, children, spec) => {
    const board = frame(Object.assign({ name: 'Open', x: 100, y: 100, width: 400, height: 400, clipsContent }, spec), children);
    page(board);
    return (await convert([board])).notes.map((note) => note.message);
  };
  const painted = (spec) => rect(Object.assign({ fills: [solid(0.2, 0.4, 0.9)] }, spec));
  const out = () => painted({ name: 'Out', x: 380, y: 20, width: 50, height: 50 });
  const sticking = await notesFor(false, [out()]);
  assert.equal(sticking.length, 1);
  assert.match(sticking[0], /Clip content is off/);
  assert.deepEqual(await notesFor(true, [out()]), [], 'a frame that clips cuts it off in Figma too');
  assert.deepEqual(await notesFor(false, [painted({ name: 'In', x: 10, y: 10, width: 380, height: 380 })]), []);
  assert.deepEqual(await notesFor(false, [painted({ name: 'Edge', x: 0, y: 0, width: 400.3, height: 400 })]), [], 'a fraction of a pixel does not count');
  assert.deepEqual(await notesFor(false, [Object.assign(out(), { visible: false })]), [], 'hidden layers show nowhere');
  assert.deepEqual(await notesFor(false, [Object.assign(out(), { opacity: 0 })]), [], 'fully transparent layers show nowhere');
  assert.deepEqual(await notesFor(false, [rect({ name: 'Empty', x: 380, y: 20, width: 50, height: 50 })]), [], 'a layer that paints nothing shows nowhere');
  assert.deepEqual(
    await notesFor(false, [frame({ name: 'Window', x: 300, y: 0, width: 100, height: 100 }, [out()])]),
    [],
    'a frame inside that clips cuts it off first',
  );
  assert.equal(
    (await notesFor(false, [group({ name: 'Cluster', x: 300, y: 0, width: 100, height: 100 }, [painted({ name: 'Far', x: 90, y: 0, width: 50, height: 50 })])])).length,
    1,
    'layers inside a group count',
  );
  // A shadow reaching past the edge, as Figma reports it in the render bounds.
  const shadowed = painted({ name: 'Shadowed', x: 350, y: 10, width: 40, height: 40, absoluteRenderBounds: { x: 440, y: 105, width: 70, height: 60 } });
  assert.equal((await notesFor(false, [shadowed])).length, 1);
  // In a turned frame, Figma's upright bounds of a layer well inside it reach past the edge; the layer itself does not.
  const turned = await notesFor(false, [painted({ name: 'Inset', x: 100, y: 100, width: 200, height: 200 })], { rotation: 45 });
  assert.equal(turned.length, 1, 'only the note that the frame arrives upright');
  assert.match(turned[0], /upright/);
  const turnedOut = await notesFor(false, [out()], { rotation: 45 });
  assert.equal(turnedOut.length, 2, 'a layer that does reach past a turned frame is still noted');
});
