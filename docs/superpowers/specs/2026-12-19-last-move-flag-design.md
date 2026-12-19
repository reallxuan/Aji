# The last move with move numbers: design

- Date: 2026-12-19
- Status: Approved by the owner on 2026-12-19 and built on `feat/last-move-flag`. Results under **Built** at the end.
- Mockups: [the corner flag variants](../../design/mockups/last-move/last-move-flag.html) (the chosen one is B2), and [the first round with real rendering](../../design/mockups/last-move/last-move-numbered.html). Both were drawn by Aji's own board code.

## Why

The owner usually shows move numbers on the last few moves (for example 最近 10 手). With numbers on, the last stone loses its dot (the number would cover it, so it is not drawn), and nothing marks the last stone apart from having the largest number. Without numbers the owner is happy with today's dot, 11% of the spacing across.

## Goals, non-goals, anti-goals

- **Goal:** when the last stone shows a move number, it can be found at a glance, on all six boards and at sub-board size, and its number stays whole.
- **Non-goals:** changing the dot when no number is shown; the hovered line's newest stone, which keeps its bold number; a setting to turn the mark off.
- **Anti-goals:** a new colour (interface design principle 3: colour is kept for the best candidate); anything drawn over the number or the variation letter badge.

## Approaches

| | Approach | Outcome |
|---|---|---|
| | A bigger dot, a ring, a blue dot, a halo, the number alone, lit coordinates; then a ring round the number, a dot under it, a blue or bold number | Rejected by the owner: they did not look good and did not fit Aji's design language. The colour options also broke principle 3 |
| A | **Corner wedge:** Fox's mark, a right triangle in the stone's lower right below the number, in the number's ink | Not chosen |
| B | **Corner flag:** a small triangle on the board at the stone's upper left, after a picture the owner liked | **Chosen** (2026-12-19) |

The flag in the board's mark ink alone was hard to tell apart, because on the light woods that ink is the colour of the grid lines. Four ways to lift it were drawn: larger, rimmed, paper-coloured and cinnabar. The owner chose **B2, rimmed**.

## Design

- **When.** The last move is a play and its stone shows a move number: numbers set to all or to the last N moves, on the main line or in try-out. The flag is drawn and the dot is not. In every other case the dot is drawn as today. A markup mark on the last stone hides its number and its dot today, and it hides the flag the same way. **[Proposed, the author's call]**
- **Shape and place.** A right triangle on the board at the point's upper left. Its right angle is 0.5 spacing left of and above the point's centre, its legs are 0.3 spacing long along the screen's axes, and its long side faces the stone. It sits in the gap between the stones, clear of its neighbours; its rim touches its own stone by about a pixel, as in the mockup. A variation badge sits at the upper right of its own point, so a badge on the point to the flag's left would cover it: then the flag takes the mirror place at the stone's upper right, where no badge can be, since badges mark empty points. The flag keeps its screen corner when the board is rotated or flipped. **[Proposed, the author's call]**
- **Ink.** The fill is the board's mark ink (`ink.mark`). The rim is a 3 CSS px stroke drawn under the fill, so 1.5 px shows round it: paper `#FDF6E3` on honey, kaya and printed, whose mark ink is dark; `#1A1A1A` on walnut, graphite and ink, whose mark ink is light. Both colours go into the board inks in `src/board/styles.ts` as one entry, so each board's look stays data.
- **Layer.** The flag is drawn with the move numbers (`drawEditOverlay`), so it appears exactly where a number does. The dot is not drawn for a last stone that shows a number. Board screenshots and copies include the flag as they include the numbers.

## Left to the builder

- The rim's width at very small sizes: it may scale with the spacing, as long as the main board keeps the mockup's look.
- A last move on the top or left line with coordinates hidden: the flag reaches past the thin edge. Keep it whole inside the board's canvas.
- Screenshot baselines for the flag on honey and on graphite, one on a black stone and one on a white stone.
- Interface design section 5.2's last-move line, updated to describe the flag.

## Built

- **Where.** `src/board/lastMoveFlag.ts` holds the shape (`lastMoveFlag`) and the drawing (`drawLastMoveFlag`); the rim colour is `flagRim` in each board's ink. `BoardCanvas` decides which last move is numbered, from the move numbers and try-out numbers it draws, hides its dot and passes it to `drawEditOverlay`, which draws the flag after the numbers. `MainBoard` now passes the game's last move as it is, or none while a line shows.
- **Rim.** `Math.min(3, 0.1 × spacing)` CSS px, so 3 px on a main board and thinner on a sub-board.
- **Edge.** On a 5×5 board 200 px across with coordinates hidden, the rim of a flag on the top-left point reached 0.29 px past the canvas. The corner now moves in just far enough to keep the rim on it; none of the other sizes tested (5, 9, 13 and 19 lines, 200 and 868 px) needed it.
- **Beside a badge.** The final review found that a variation badge on the point to the flag's left hid about half of it, right angle included. The owner left the choice to the author, who kept the upper left and added the move to the upper right when a badge's box covers the flag (`flagSide` in `badges.ts`, judged on the screen, so it holds on a rotated board). Pinned by `last-move-flag-beside-badge@2x`.
- **Tests.** `lastMoveFlag.test.ts` (place, every orientation, clear of its stone and its neighbours, rim width, the edge with coordinates hidden, stroke then fill in the board's inks), five `BoardCanvas` tests (a numbered last move, one without a number, a try-out number, a mark on it, a hovered line) and two screenshot baselines, `last-move-flag-honey@2x` on a white stone and `last-move-flag-graphite@2x` on a black stone.
- **In the browser** (`pnpm dev`, `?scenario=analysing`): on honey the flag replaced the dot on a numbered last stone and the dot came back with numbers off; a flag on the top line reached into the coordinate band without covering a letter; a try-out move got the flag and the previous last stone lost it; on graphite at 375 × 812 the flag was light with a dark rim. In try-out the flag lies over the upper left of the amber dashed ring, which stays readable. The hovered line was checked by test only: the browser game had no candidates showing at that point.
