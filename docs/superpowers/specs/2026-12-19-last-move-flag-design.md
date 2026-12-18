# The last move with move numbers: design

- Date: 2026-12-19
- Status: Proposed to the owner
- Mockups: [the corner flag variants](../../design/mockups/last-move/last-move-flag.html) (the chosen one is B2), and [the first round with real rendering](../../design/mockups/last-move/last-move-numbered.html). Both were drawn by Aji's own board code.

## Why

The owner usually shows move numbers on the last few moves (for example 最近 10 手). The last-move dot is drawn on the stone layer and the numbers on the layer above it, so with numbers on, the number covers the dot and nothing marks the last stone apart from having the largest number. Without numbers the owner is happy with today's dot, 11% of the spacing across.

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
- **Shape and place.** A right triangle on the board at the point's upper left. Its right angle is 0.5 spacing left of and above the point's centre, its legs are 0.3 spacing long along the screen's axes, and its long side faces the stone. It sits in the gap between the stones, clear of its own stone and its neighbours. The variation badge keeps the upper right. The flag stays at the upper left of the screen when the board is rotated or flipped. **[Proposed, the author's call]**
- **Ink.** The fill is the board's mark ink (`ink.mark`). The rim is a 3 CSS px stroke drawn under the fill, so 1.5 px shows round it: paper `#FDF6E3` on honey, kaya and printed, whose mark ink is dark; `#1A1A1A` on walnut, graphite and ink, whose mark ink is light. Both colours go into the board inks in `src/board/styles.ts` as one entry, so each board's look stays data.
- **Layer.** The flag is drawn with the move numbers (`drawEditOverlay`), so it appears exactly where a number does. `drawStones` no longer draws the dot for a last stone that shows a number. Board screenshots and copies include the flag as they include the numbers.

## Left to the builder

- The rim's width at very small sizes: it may scale with the spacing, as long as the main board keeps the mockup's look.
- A last move on the top or left line with coordinates hidden: the flag reaches past the thin edge. Keep it whole inside the board's canvas.
- Screenshot baselines for the flag on honey and on graphite, one on a black stone and one on a white stone.
- Interface design section 5.2's last-move line, updated to describe the flag.
