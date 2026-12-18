import type { Point } from '../transport/generated/Point';
import { gridPosition, type BoardGeometry } from './geometry';
import type { BoardInk } from './styles';

/**
 * Which upper corner of its point the flag takes: the upper left, unless a variation badge on the
 * point to its left covers that gap; then the upper right, where no badge can be, since a badge
 * sits at the upper right of an empty point.
 */
export type FlagSide = 'left' | 'right';

/**
 * The flag that marks a last move whose stone shows a move number (last move flag design): a
 * right triangle on the board at one of the point's upper corners, in the gap between the stones,
 * with its long side towards the stone. CSS pixels; `corner` is the right angle.
 */
export interface FlagShape {
  corner: Point;
  leg: number;
  rim: number;
  side: FlagSide;
}

/** The right angle's offset up and to the side of the point's centre, as a share of the spacing. */
const CORNER_SHARE = 0.5;
const LEG_SHARE = 0.3;
/** The rim's stroke: 3 CSS px on a main board, thinner where the spacing is small. */
const RIM_MAX = 3;
const RIM_SHARE = 0.1;

/**
 * The flag of the last move at `point`. Offset in screen space, so it stays at the same upper
 * corner of its stone however the board is rotated or flipped. On an edge line of a small board
 * with the coordinates hidden, the corner moves in just far enough to keep the rim on the canvas.
 * Pure.
 */
export function lastMoveFlag(g: BoardGeometry, point: Point, side: FlagSide = 'left'): FlagShape {
  const at = gridPosition(g, point);
  const s = g.spacing;
  const rim = Math.min(RIM_MAX, RIM_SHARE * s);
  const canvas = g.lines[g.lines.length - 1] + g.margin;
  const x =
    side === 'left'
      ? Math.max(rim / 2, at.x - CORNER_SHARE * s)
      : Math.min(canvas - rim / 2, at.x + CORNER_SHARE * s);
  const y = Math.max(rim / 2, at.y - CORNER_SHARE * s);
  return { corner: { x, y }, leg: LEG_SHARE * s, rim, side };
}

/**
 * Draws the flag in CSS pixels (the caller sets the device-pixel transform): the rim first, so
 * half of it shows round the fill in the board's mark ink.
 */
export function drawLastMoveFlag(
  ctx: CanvasRenderingContext2D,
  g: BoardGeometry,
  point: Point,
  ink: BoardInk,
  side: FlagSide = 'left',
): void {
  const { corner, leg, rim } = lastMoveFlag(g, point, side);
  // The top leg runs from the corner towards the stone.
  const across = side === 'left' ? leg : -leg;
  ctx.save();
  ctx.beginPath();
  ctx.moveTo(corner.x, corner.y);
  ctx.lineTo(corner.x + across, corner.y);
  ctx.lineTo(corner.x, corner.y + leg);
  ctx.closePath();
  ctx.lineWidth = rim;
  ctx.lineJoin = 'round';
  ctx.strokeStyle = ink.flagRim;
  ctx.stroke();
  ctx.fillStyle = ink.mark;
  ctx.fill();
  ctx.restore();
}
