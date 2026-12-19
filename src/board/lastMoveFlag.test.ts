import { describe, expect, it } from 'vitest';
import type { Point } from '../transport/generated/Point';
import { boardGeometry, gridPosition } from './geometry';
import { drawLastMoveFlag, lastMoveFlag } from './lastMoveFlag';
import type { Orientation } from './orientation';
import { BOARD_STYLES } from './styles';

const distance = (a: Point, b: Point) => Math.hypot(a.x - b.x, a.y - b.y);

describe('lastMoveFlag', () => {
  it('sits at the upper left of its point, 0.3 spacing long', () => {
    const g = boardGeometry(400, 19);
    const f = lastMoveFlag(g, { x: 3, y: 3 });
    const at = gridPosition(g, { x: 3, y: 3 });
    expect(f.corner.x).toBeCloseTo(at.x - 0.5 * g.spacing);
    expect(f.corner.y).toBeCloseTo(at.y - 0.5 * g.spacing);
    expect(f.leg).toBeCloseTo(0.3 * g.spacing);
  });

  it('stays at the screen upper left of its stone on a rotated or flipped board', () => {
    const point = { x: 2, y: 5 };
    for (const orientation of [0, 1, 2, 3, 4, 5, 6, 7] as Orientation[]) {
      const g = boardGeometry(400, 9, true, orientation);
      const at = gridPosition(g, point);
      const f = lastMoveFlag(g, point);
      expect(f.corner.x, `orientation ${orientation}`).toBeCloseTo(at.x - 0.5 * g.spacing);
      expect(f.corner.y, `orientation ${orientation}`).toBeCloseTo(at.y - 0.5 * g.spacing);
    }
  });

  it('clears its own stone and the three stones up and left of it', () => {
    const g = boardGeometry(868, 19);
    const s = g.spacing;
    const at = gridPosition(g, { x: 9, y: 9 });
    const { corner, leg } = lastMoveFlag(g, { x: 9, y: 9 });
    const vertices = [
      corner,
      { x: corner.x + leg, y: corner.y },
      { x: corner.x, y: corner.y + leg },
    ];
    const centres = [
      at,
      { x: at.x - s, y: at.y },
      { x: at.x, y: at.y - s },
      { x: at.x - s, y: at.y - s },
    ];
    for (const v of vertices)
      for (const c of centres) expect(distance(v, c)).toBeGreaterThan(g.stoneRadius);
    const middle = { x: corner.x + leg / 2, y: corner.y + leg / 2 };
    expect(distance(middle, at)).toBeGreaterThan(g.stoneRadius);
  });

  it('has a 3 px rim on a main board and a thinner one on a small board', () => {
    expect(lastMoveFlag(boardGeometry(868, 19), { x: 3, y: 3 }).rim).toBe(3);
    const small = boardGeometry(200, 19);
    expect(lastMoveFlag(small, { x: 3, y: 3 }).rim).toBeCloseTo(0.1 * small.spacing);
  });

  it('stays whole inside the canvas at the top-left point with coordinates hidden', () => {
    for (const boardSize of [5, 9, 13, 19])
      for (const cssSize of [200, 868]) {
        const g = boardGeometry(cssSize, boardSize, false);
        const f = lastMoveFlag(g, { x: 0, y: 0 });
        const label = `${boardSize} on ${cssSize}`;
        expect(f.corner.x - f.rim / 2, label).toBeGreaterThanOrEqual(0);
        expect(f.corner.y - f.rim / 2, label).toBeGreaterThanOrEqual(0);
      }
  });
});

describe('lastMoveFlag on the right', () => {
  it('mirrors to the upper right of its point', () => {
    const g = boardGeometry(400, 19);
    const f = lastMoveFlag(g, { x: 3, y: 3 }, 'right');
    const at = gridPosition(g, { x: 3, y: 3 });
    expect(f.side).toBe('right');
    expect(f.corner.x).toBeCloseTo(at.x + 0.5 * g.spacing);
    expect(f.corner.y).toBeCloseTo(at.y - 0.5 * g.spacing);
    expect(f.leg).toBeCloseTo(0.3 * g.spacing);
  });

  it('clears its own stone and the three stones up and right of it', () => {
    const g = boardGeometry(868, 19);
    const s = g.spacing;
    const at = gridPosition(g, { x: 9, y: 9 });
    const { corner, leg } = lastMoveFlag(g, { x: 9, y: 9 }, 'right');
    const vertices = [
      corner,
      { x: corner.x - leg, y: corner.y },
      { x: corner.x, y: corner.y + leg },
    ];
    const centres = [
      at,
      { x: at.x + s, y: at.y },
      { x: at.x, y: at.y - s },
      { x: at.x + s, y: at.y - s },
    ];
    for (const v of vertices)
      for (const c of centres) expect(distance(v, c)).toBeGreaterThan(g.stoneRadius);
    const middle = { x: corner.x - leg / 2, y: corner.y + leg / 2 };
    expect(distance(middle, at)).toBeGreaterThan(g.stoneRadius);
  });

  it('stays whole inside the canvas at the top-right point with coordinates hidden', () => {
    for (const boardSize of [5, 9, 13, 19])
      for (const cssSize of [200, 868]) {
        const g = boardGeometry(cssSize, boardSize, false);
        const f = lastMoveFlag(g, { x: boardSize - 1, y: 0 }, 'right');
        const label = `${boardSize} on ${cssSize}`;
        expect(f.corner.x + f.rim / 2, label).toBeLessThanOrEqual(cssSize);
        expect(f.corner.y - f.rim / 2, label).toBeGreaterThanOrEqual(0);
      }
  });
});

describe('drawLastMoveFlag', () => {
  it('strokes the rim in the rim ink, then fills in the mark ink', () => {
    const ctx = document.createElement('canvas').getContext('2d')!;
    const g = boardGeometry(868, 19);
    const ink = BOARD_STYLES.honey.ink;
    drawLastMoveFlag(ctx, g, { x: 3, y: 3 }, ink);
    const mock = ctx as unknown as {
      __getDrawCalls(): Array<{ type: string }>;
      __getEvents(): Array<{ type: string; props: Record<string, number | string> }>;
    };
    expect(mock.__getDrawCalls().map((c) => c.type)).toEqual(['stroke', 'fill']);
    const set = (type: string) => mock.__getEvents().find((e) => e.type === type)?.props.value;
    expect(set('strokeStyle')).toBe(ink.flagRim.toLowerCase());
    expect(set('fillStyle')).toBe(ink.mark.toLowerCase());
    expect(set('lineWidth')).toBe(lastMoveFlag(g, { x: 3, y: 3 }).rim);
    expect(set('lineJoin')).toBe('round');
  });

  it('draws the right flag with its top leg running left', () => {
    const ctx = document.createElement('canvas').getContext('2d')!;
    const g = boardGeometry(868, 19);
    drawLastMoveFlag(ctx, g, { x: 3, y: 3 }, BOARD_STYLES.honey.ink, 'right');
    const events = (
      ctx as unknown as {
        __getEvents(): Array<{ type: string; props: Record<string, number> }>;
      }
    ).__getEvents();
    const start = events.find((e) => e.type === 'moveTo')!.props;
    const next = events.find((e) => e.type === 'lineTo')!.props;
    expect(start.x).toBeCloseTo(lastMoveFlag(g, { x: 3, y: 3 }, 'right').corner.x);
    expect(next.x).toBeLessThan(start.x);
    expect(next.y).toBeCloseTo(start.y);
  });
});
