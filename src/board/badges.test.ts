import { describe, expect, it } from 'vitest';
import { badgesFor, drawEditOverlay, flagSide, type Badge } from './badges';
import type { Continuation } from '../transport/generated/Continuation';
import type { Color } from '../transport/generated/Color';
import type { Point } from '../transport/generated/Point';
import { boardGeometry, gridPosition } from './geometry';
import type { Orientation } from './orientation';

it('badges letter the continuations in record order, amber for try-out', () => {
  const branches: Continuation[] = [
    { node: 3, mv: { type: 'play', x: 2, y: 2 }, tryout: false },
    { node: 5, mv: { type: 'pass' }, tryout: false },
    { node: 8, mv: { type: 'play', x: 6, y: 4 }, tryout: true },
  ];
  expect(badgesFor(branches.slice(0, 1), [])).toEqual([]);
  expect(badgesFor(branches, [{ move: { type: 'play', x: 6, y: 4 } }])).toEqual([
    { point: { x: 2, y: 2 }, letter: 'A', tryout: false, outlined: true },
    { point: { x: 6, y: 4 }, letter: 'C', tryout: true, outlined: false },
  ]);
});

describe('the last move flag beside a variation badge', () => {
  const badge = (point: Point): Badge => ({ point, letter: 'A', tryout: false, outlined: true });
  const last = { x: 5, y: 5 };

  it('moves to the upper right when a badge sits on the point to its left', () => {
    const g = boardGeometry(560, 19);
    expect(flagSide(g, last, [badge({ x: 4, y: 5 })])).toBe('right');
  });

  it('stays at the upper left beside badges anywhere else', () => {
    const g = boardGeometry(560, 19);
    expect(flagSide(g, last, [])).toBe('left');
    for (const p of [
      { x: 5, y: 4 },
      { x: 4, y: 4 },
      { x: 6, y: 5 },
      { x: 6, y: 4 },
      { x: 4, y: 6 },
    ])
      expect(flagSide(g, last, [badge(p)]), `badge at ${p.x},${p.y}`).toBe('left');
  });

  it('judges the left neighbour on the screen of a rotated or flipped board', () => {
    for (const orientation of [0, 1, 2, 3, 4, 5, 6, 7] as Orientation[]) {
      const g = boardGeometry(560, 19, true, orientation);
      const at = gridPosition(g, last);
      const neighbours = [
        { x: 4, y: 5 },
        { x: 6, y: 5 },
        { x: 5, y: 4 },
        { x: 5, y: 6 },
      ];
      const left = neighbours.find((n) => {
        const p = gridPosition(g, n);
        return Math.abs(p.x - (at.x - g.spacing)) < 0.01 && Math.abs(p.y - at.y) < 0.01;
      })!;
      expect(flagSide(g, last, [badge(left)]), `orientation ${orientation}`).toBe('right');
      for (const other of neighbours.filter((n) => n !== left))
        expect(flagSide(g, last, [badge(other)]), `orientation ${orientation}`).toBe('left');
    }
  });

  it('draws the flag at the upper right when a badge is on its left', () => {
    const view = { cssSize: 560, dpr: 1, boardSize: 19 };
    const stones: (Color | null)[] = Array.from({ length: 361 }, () => null);
    stones[5 * 19 + 5] = 'black';
    const ctx = document.createElement('canvas').getContext('2d')!;
    drawEditOverlay(
      ctx,
      view,
      stones,
      [badge({ x: 4, y: 5 })],
      [],
      [{ point: last, n: 9 }],
      undefined,
      last,
    );
    const events = (
      ctx as unknown as { __getEvents(): Array<{ type: string; props: Record<string, number> }> }
    ).__getEvents();
    const g = boardGeometry(560, 19);
    const at = gridPosition(g, last);
    expect(events.find((e) => e.type === 'moveTo')!.props.x).toBeCloseTo(at.x + 0.5 * g.spacing);
  });
});
