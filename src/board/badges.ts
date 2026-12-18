import type { Continuation } from '../transport/generated/Continuation';
import type { Color } from '../transport/generated/Color';
import type { Move } from '../transport/generated/Move';
import type { Point } from '../transport/generated/Point';
import type { BoardView } from './drawBoard';
import { drawLastMoveFlag, lastMoveFlag, type FlagSide } from './lastMoveFlag';
import { BOARD_STYLES } from './styles';
import { gridPosition, boardGeometry, type BoardGeometry } from './geometry';

export interface Badge {
  point: Point;
  letter: string;
  tryout: boolean;
  outlined: boolean;
}
export type StoneNumber = { point: Point; n: number };

/** A through Z, then AA, AB, ...; passes and setup children keep their slots in the tree. */
export function branchLetter(index: number): string {
  let letter = '';
  for (let i = index + 1; i > 0; i = Math.floor((i - 1) / 26))
    letter = String.fromCharCode(65 + ((i - 1) % 26)) + letter;
  return letter;
}

export function badgesFor(
  continuations: readonly Continuation[],
  candidates: ReadonlyArray<{ move: Move }>,
): Badge[] {
  if (continuations.length < 2) return [];
  return continuations.flatMap(({ mv, tryout }, index) => {
    if (mv?.type !== 'play') return [];
    const outlined = !candidates.some(
      ({ move }) => move.type === 'play' && move.x === mv.x && move.y === mv.y,
    );
    return [{ point: { x: mv.x, y: mv.y }, letter: branchLetter(index), tryout, outlined }];
  });
}

function badgeBox(g: BoardGeometry, point: Point) {
  const at = gridPosition(g, point);
  return {
    x: at.x + 0.22 * g.spacing,
    y: at.y - 0.62 * g.spacing,
    size: 0.4 * g.spacing,
  };
}

/**
 * The upper corner the last move flag at `flag` takes: the upper left, unless a badge's box covers
 * that flag (a badge on the point to its screen left); then the upper right. Pure.
 */
export function flagSide(g: BoardGeometry, flag: Point, badges: readonly Badge[]): FlagSide {
  const { corner, leg, rim } = lastMoveFlag(g, flag, 'left');
  const left = corner.x - rim / 2,
    top = corner.y - rim / 2,
    right = corner.x + leg + rim / 2,
    bottom = corner.y + leg + rim / 2;
  const covered = badges.some(({ point }) => {
    const b = badgeBox(g, point);
    return b.x < right && b.x + b.size > left && b.y < bottom && b.y + b.size > top;
  });
  return covered ? 'right' : 'left';
}

export function badgeAt(g: BoardGeometry, badges: readonly Badge[], x: number, y: number) {
  return badges.find(({ point }) => {
    const b = badgeBox(g, point);
    return x >= b.x && x <= b.x + b.size && y >= b.y && y <= b.y + b.size;
  });
}

export function drawEditOverlay(
  ctx: CanvasRenderingContext2D,
  view: BoardView,
  stones: readonly (Color | null)[],
  badges: readonly Badge[],
  tryout: readonly StoneNumber[],
  numbers: readonly StoneNumber[] = [],
  marked?: ReadonlySet<number>,
  /** A last move whose stone shows a number: it gets the last move flag instead of the dot. */
  flag: Point | null = null,
) {
  const g = boardGeometry(view.cssSize, view.boardSize, view.coordinates, view.orientation);
  if (g.spacing <= 0) return;
  ctx.save();
  ctx.setTransform(view.dpr, 0, 0, view.dpr, 0, 0);
  ctx.clearRect(0, 0, view.cssSize, view.cssSize);
  ctx.textAlign = 'center';
  ctx.textBaseline = 'middle';
  const s = g.spacing;
  const amber = '#e2a33b';
  const ink = BOARD_STYLES[view.style ?? 'honey'].ink;
  const number = ({ point, n }: StoneNumber) => {
    if (marked?.has(point.y * view.boardSize + point.x)) return;
    ctx.fillStyle = stones[point.y * view.boardSize + point.x] === 'black' ? '#f2f0ea' : '#1a1a1a';
    ctx.font = `600 ${s * 0.42}px Inter`;
    const at = gridPosition(g, point);
    ctx.fillText(String(n), at.x, at.y + 0.5);
  };
  numbers.forEach(number);
  for (const entry of tryout) {
    const { point } = entry;
    ctx.strokeStyle = amber;
    ctx.lineWidth = 1.6;
    ctx.setLineDash([2.5, 2]);
    ctx.beginPath();
    const at = gridPosition(g, point);
    ctx.arc(at.x, at.y, s * 0.56, 0, Math.PI * 2);
    ctx.stroke();
    number(entry);
  }
  ctx.setLineDash([]);
  if (flag && !marked?.has(flag.y * view.boardSize + flag.x))
    drawLastMoveFlag(ctx, g, flag, ink, flagSide(g, flag, badges));
  // Siblings can record the same move. A single plus-marked badge opens their chooser.
  const byPoint = new Map<number, Badge[]>();
  for (const b of badges) {
    const key = b.point.y * view.boardSize + b.point.x;
    const group = byPoint.get(key);
    if (group) group.push(b);
    else byPoint.set(key, [b]);
  }
  for (const group of byPoint.values()) {
    const b = group[0];
    const tryout = group.some((choice) => choice.tryout);
    if (b.outlined) {
      ctx.strokeStyle = ink.badgeOutline;
      ctx.lineWidth = 1.3;
      ctx.beginPath();
      const at = gridPosition(g, b.point);
      ctx.arc(at.x, at.y, s * 0.42, 0, Math.PI * 2);
      ctx.stroke();
    }
    const { x, y, size } = badgeBox(g, b.point);
    ctx.fillStyle = tryout ? amber : ink.badgeFill;
    ctx.beginPath();
    ctx.roundRect(x, y, size, size, size * 0.22);
    ctx.fill();
    ctx.fillStyle = tryout ? '#1f1a14' : ink.badgeLetter;
    ctx.font = `700 ${size * 0.72}px Inter`;
    ctx.fillText(
      group.length > 1 ? `${b.letter}+` : b.letter,
      x + size / 2,
      y + size / 2 + 0.5,
      size * 0.95,
    );
  }
  ctx.restore();
}
