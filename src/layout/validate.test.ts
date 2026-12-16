import { layoutFrame } from './frameGeometry';

import { describe, expect, it } from 'vitest';
import type { Layout, Node } from './model';
import { PRESET_IDS, presetLayout } from './presets';
import { validateLayout } from './validate';

const panel = (kind: string, extra: object = {}) => ({ type: 'panel', panel: { kind, ...extra } });
const layoutWith = (children: unknown[], weights?: number[]) => ({
  version: 1,
  preset: 'custom',
  root: { type: 'split', dir: 'row', children, weights: weights ?? children.map(() => 1) },
  hidden: [],
  lines: 'board',
});
const column = (children: unknown[]) => ({
  type: 'split',
  dir: 'column',
  children,
  weights: children.map(() => 1),
});

/** Every panel ref in tree order, tabs included. */
function refs(node: Node): string[] {
  if (node.type === 'board') return ['board'];
  if (node.type === 'panel') return [node.panel.kind];
  if (node.type === 'tabs') return node.panels.map((p) => p.kind);
  return node.children.flatMap(refs);
}

describe('validateLayout', () => {
  it('every preset survives validation unchanged', () => {
    for (const id of PRESET_IDS) expect(validateLayout(presetLayout(id))).toEqual(presetLayout(id));
  });

  it('the default preset has 波动 as a tab beside 候选 (P2 M2 design 5.4)', () => {
    expect(refs(presetLayout('default').root)).toEqual([
      'board',
      'header',
      'winrate',
      'trend',
      'candidates',
      'swings',
      'comments',
      'tree',
      'live',
    ]);
    for (const id of PRESET_IDS.filter((id) => id !== 'default')) {
      expect(refs(presetLayout(id).root)).not.toContain('swings');
    }
  });

  it('stored_layouts_without_swings_still_validate', () => {
    // A layout stored before M2: the M1 default, without 波动.
    const stored = {
      ...layoutWith([
        { type: 'board' },
        column([panel('header'), panel('winrate'), panel('trend'), panel('candidates')]),
      ]),
      preset: 'default',
    };
    const v = validateLayout(stored);
    expect(v.preset).toBe('default');
    expect(refs(v.root)).toEqual(['board', 'header', 'winrate', 'trend', 'candidates', 'live']);
    // And a stored 波动 is a known panel.
    const withSwings = validateLayout(
      layoutWith([{ type: 'board' }, column([panel('header'), panel('swings')])]),
    );
    expect(refs(withSwings.root)).toEqual(['board', 'header', 'swings']);
  });

  it('unknown kinds and duplicates are dropped', () => {
    const v = validateLayout(
      layoutWith([
        { type: 'board' },
        column([panel('header'), panel('mystery'), panel('trend'), panel('trend')]),
      ]),
    );
    expect(refs(v.root)).toEqual(['board', 'header', 'trend']);
  });

  it('a second sub-board of another rank is not a duplicate', () => {
    const v = validateLayout(
      layoutWith([
        { type: 'board' },
        column([panel('header'), panel('subboard', { rank: 1 }), panel('subboard', { rank: 2 })]),
      ]),
    );
    expect(refs(v.root)).toEqual(['board', 'header', 'subboard', 'subboard']);
  });

  it('a layout without the board is the default', () => {
    expect(validateLayout(layoutWith([column([panel('header')])]))).toEqual(
      presetLayout('default'),
    );
  });

  it('a layout without the header is the default', () => {
    expect(validateLayout(layoutWith([{ type: 'board' }, column([panel('trend')])]))).toEqual(
      presetLayout('default'),
    );
  });

  it('a board inside a column is not the board', () => {
    expect(validateLayout(layoutWith([column([panel('header'), { type: 'board' }])]))).toEqual(
      presetLayout('default'),
    );
  });

  it('version 2 is the default', () => {
    expect(validateLayout({ ...presetLayout('classic'), version: 2 })).toEqual(
      presetLayout('default'),
    );
  });

  it('weights are normalised', () => {
    const v = validateLayout(
      layoutWith(
        [{ type: 'board' }, column([panel('header')]), column([panel('trend')])],
        [1, 3, 1],
      ),
    );
    expect(v.root.weights).toEqual([0.2, 0.6, 0.2]);
    const bad = validateLayout(
      layoutWith([{ type: 'board' }, column([panel('header')])], [Number.NaN, -1]),
    );
    expect(bad.root.weights).toEqual([0.5, 0.5]);
  });

  it('a split left with one child collapses', () => {
    const v = validateLayout(
      layoutWith([{ type: 'board' }, column([panel('header'), column([panel('trend')])])]),
    );
    const side = v.root.children[1];
    expect(side.type === 'split' && side.children[1]).toEqual({
      type: 'panel',
      panel: { kind: 'trend' },
    });
  });

  it('empty tabs go and single tabs become panels, with active clamped', () => {
    const v = validateLayout(
      layoutWith([
        { type: 'board' },
        column([
          panel('header'),
          { type: 'tabs', panels: [], active: 0 },
          { type: 'tabs', panels: [{ kind: 'trend' }, { kind: 'candidates' }], active: 9 },
          { type: 'tabs', panels: [{ kind: 'winrate' }], active: 0 },
        ]),
      ]),
    );
    const side = v.root.children[1];
    if (side.type !== 'split') throw new Error('expected a column');
    expect(side.children).toEqual([
      { type: 'panel', panel: { kind: 'header' } },
      { type: 'tabs', panels: [{ kind: 'trend' }, { kind: 'candidates' }], active: 1 },
      { type: 'panel', panel: { kind: 'winrate' } },
    ]);
  });

  it('a hidden panel that is also shown is not hidden, and bad hidden entries go', () => {
    const v = validateLayout({
      ...layoutWith([{ type: 'board' }, column([panel('header'), panel('trend')])]),
      hidden: [
        { panel: { kind: 'trend' }, besides: null, side: 'after' },
        { panel: { kind: 'candidates' }, besides: { kind: 'header' }, side: 'after' },
        { panel: { kind: 'header' }, besides: null, side: 'after' },
        { panel: { kind: 'nope' }, besides: null, side: 'after' },
      ],
    });
    expect(v.hidden).toEqual([
      { panel: { kind: 'candidates' }, besides: { kind: 'header' }, side: 'after' },
    ]);
  });

  it('random json never throws', () => {
    let seed = 7;
    const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
    const pick = <T>(xs: T[]) => xs[Math.floor(random() * xs.length)];
    const junk = (depth: number): unknown => {
      const r = random();
      if (depth > 3 || r < 0.2) return pick([null, 1, 'x', [], {}, { type: 'board' }]);
      if (r < 0.5)
        return panel(pick(['header', 'trend', 'subboard', 'bad']), { rank: pick([1, 4, 'a']) });
      if (r < 0.6)
        return { type: 'tabs', panels: [{ kind: 'trend' }, 3], active: pick([0, -1, 'z']) };
      const children = Array.from({ length: Math.floor(random() * 4) }, () => junk(depth + 1));
      return {
        type: 'split',
        dir: pick(['row', 'column', 'diagonal']),
        children,
        weights: pick([[], [1, 'a'], null]),
      };
    };
    for (let i = 0; i < 200; i++) {
      const raw = { version: 1, preset: 'custom', root: junk(0), hidden: junk(2), lines: 'x' };
      const v: Layout = validateLayout(raw);
      expect(v.root.type).toBe('split');
      expect(refs(v.root).filter((r) => r === 'board')).toHaveLength(1);
      expect(refs(v.root)).toContain('header');
    }
  });
});

it('an old default layout validates without the new panels, including in a wide window', () => {
  const saved = {
    ...layoutWith([
      { type: 'board' },
      column([
        panel('header'),
        panel('winrate'),
        panel('trend'),
        { type: 'tabs', panels: [{ kind: 'candidates' }, { kind: 'swings' }], active: 1 },
      ]),
    ]),
    preset: 'default',
  };
  const layout = validateLayout(saved);
  expect(refs(layout.root)).not.toContain('tree');
  const frame = layoutFrame(layout, 1920, 1080, () => ({ width: 200, height: 120 }));
  expect(refs(frame.layout.root)).not.toContain('comments');
  expect(refs(frame.layout.root)).toContain('swings');
});

describe('live in stored default layouts', () => {
  const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v)) as T;
  const group = (l: Layout) => {
    const find = (n: Node): Node | null =>
      n.type === 'tabs'
        ? n
        : n.type === 'split'
          ? (n.children.map(find).find((c) => c !== null) ?? null)
          : null;
    const g = find(l.root);
    if (!g || g.type !== 'tabs') throw new Error('no tabs');
    return g;
  };

  it('adds live to a stored default layout that lacks it', () => {
    const stored = presetLayout('default');
    const g = group(stored);
    g.panels = g.panels.filter((p) => p.kind !== 'live');
    g.active = g.panels.findIndex((p) => p.kind === 'comments');
    const out = validateLayout(clone(stored));
    const og = group(out);
    expect(og.panels.map((p) => p.kind)).toEqual([
      'candidates',
      'swings',
      'comments',
      'tree',
      'live',
    ]);
    expect(out.preset).toBe('default');
    expect(og.panels[og.active].kind).toBe('comments');
  });

  it('adds live to an old default layout without a record group', () => {
    const raw = {
      ...layoutWith([
        { type: 'board' },
        column([
          panel('header'),
          { type: 'tabs', panels: [{ kind: 'candidates' }, { kind: 'swings' }], active: 1 },
        ]),
      ]),
      preset: 'default',
    };
    const out = validateLayout(raw);
    const og = group(out);
    expect(og.panels.map((p) => p.kind)).toEqual(['candidates', 'swings', 'live']);
    expect(og.active).toBe(1);
    expect(out.preset).toBe('default');
  });

  it('adds live as a panel when a default layout has no tab group', () => {
    const raw = {
      ...layoutWith([
        { type: 'board' },
        column([panel('header'), panel('winrate'), panel('candidates')]),
      ]),
      preset: 'default',
    };
    const out = validateLayout(raw);
    const col = out.root.children[1];
    expect(col.type).toBe('split');
    expect(refs(col)).toEqual(['header', 'winrate', 'candidates', 'live']);
    expect(out.preset).toBe('default');
  });

  it('leaves a custom layout without live unchanged', () => {
    const raw = { ...presetLayout('classic'), preset: 'custom' };
    expect(validateLayout(clone(raw))).toEqual(raw);
  });

  it('does not add live when it is hidden', () => {
    const stored = presetLayout('default');
    const g = group(stored);
    g.panels = g.panels.filter((p) => p.kind !== 'live');
    stored.hidden = [{ panel: { kind: 'live' }, besides: { kind: 'tree' }, side: 'after' }];
    const out = validateLayout(clone(stored));
    expect(refs(out.root)).not.toContain('live');
    expect(out.hidden.map((h) => h.panel.kind)).toEqual(['live']);
  });

  it('adds live to an old four-tab default in both the single and the wide form', () => {
    const raw = {
      ...layoutWith([
        { type: 'board' },
        column([
          panel('header'),
          {
            type: 'tabs',
            panels: ['candidates', 'swings', 'comments', 'tree'].map((kind) => ({ kind })),
            active: 2,
          },
        ]),
      ]),
      preset: 'default',
      wideTabs: { analysis: 'swings', record: 'comments' },
    };
    const out = validateLayout(clone(raw));
    expect(out.preset).toBe('default');
    expect(group(out).panels.map((p) => p.kind)).toEqual([
      'candidates',
      'swings',
      'comments',
      'tree',
      'live',
    ]);
    const frame = layoutFrame(out, 1920, 1080, () => ({ width: 200, height: 120 }));
    const record = frame.layout.root;
    const recordGroup = (n: Node): Node | null =>
      n.type === 'tabs' && n.panels.some((p) => p.kind === 'tree')
        ? n
        : n.type === 'split'
          ? (n.children.map(recordGroup).find((c) => c !== null) ?? null)
          : null;
    const rg = recordGroup(record);
    if (!rg || rg.type !== 'tabs') throw new Error('no record group');
    expect(rg.panels.map((p) => p.kind)).toEqual(['tree', 'comments', 'live']);
    expect(rg.panels[rg.active].kind).toBe('comments');
    expect(frame.layout.preset).toBe('default');
  });

  it('reads live as a wide record tab', () => {
    const stored = {
      ...presetLayout('default'),
      wideTabs: { analysis: 'candidates', record: 'live' },
    };
    expect(validateLayout(clone(stored)).wideTabs).toEqual({
      analysis: 'candidates',
      record: 'live',
    });
  });
});
