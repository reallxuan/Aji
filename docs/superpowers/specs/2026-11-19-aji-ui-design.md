# Aji Interface Design

- Date: 2026-11-19
- Status: Agreed with the owner in a design session; not yet reviewed as a written document
- Scope: the main screen and the first-run engine setup. These are the screens Phase 1 builds.
- Markers: **[Decided]** was decided by the owner. **[Proposed]** was chosen while designing and can be overturned. **[Open]** is not settled.

This document records the outcome of a visual design session. It sits beside the [project charter](2026-11-19-aji-project-charter-design.md), which remains the source of truth for scope and architecture. Chinese appears here only where it is interface text.

Reference screenshots are in [`docs/design/mockups/`](../../design/mockups/). They were rendered from static mockups and show intent, not final pixels:

| File | Shows |
|---|---|
| `main-dark.jpg` | Main screen, dark theme |
| `main-light.jpg` | Main screen, light theme |
| `setup-1-detect.jpg` to `setup-5-install.jpg` | First-run engine setup as first drawn in five steps; the first two are now one page (section 7) |

## 1. Principles

1. **The board is the interface.** It is a square on a landscape screen, so its size is set by window height. Nothing may take vertical space from it: no top bar, no bottom bar. Horizontal space is cheap and holds everything else. **[Decided]**
2. **The interface gets out of the way.** Neutral greys only. The wooden board is the one warm, saturated object on screen. **[Decided]** The dark boards (石墨 and 墨黑, [dark boards design](2026-11-26-dark-boards-design.md)) are neutral by the owner's choice; with one of them chosen, nothing on screen is warm but the candidate discs.
3. **Colour means evaluation.** The only accent colour appears on the best candidate move. It is not reused for selection, buttons or decoration. **[Decided]**
4. **One panel, not cards.** The right side is a single surface divided by hairlines. No rounded, bordered, floating cards. **[Decided]** The owner rejected a cream background with white rounded cards as generic.
5. **Numbers are the content.** Win rates, score leads and visit counts are what users read most, so numerals get a typeface chosen for them.

## 2. Themes

Two themes, dark and light. The default follows the operating system; when the system preference cannot be read, dark is used. **[Decided]**

| Token | Dark | Light | Used for |
|---|---|---|---|
| `ground` | `#161618` | `#E3E3E0` | Window background around the board |
| `panel` | `#1E1E21` | `#F5F5F3` | Right-hand panel |
| `hairline` | `#303035` | `#D6D6D2` | Section dividers, panel edge |
| `divider-soft` | `#28282C` | `#E6E6E2` | Table row dividers, selected row fill (dark) |
| `text` | `#ECEAE4` | `#1D1D1B` | Primary text, win-rate line |
| `text-muted` | `#A3A19A` | `#5E5E5A` | Labels, secondary values, icons |
| `line` | `#5A5A61` | `#A3A39E` | Tree connectors, inactive outlines |
| `score` | `#E3A548` | `#B26A00` | Score-lead line and its axis labels |
| `engine-ok` | `#1E8E5A` | `#1E8E5A` | Engine running indicator |
| `engine-error` | `#E5484D` | `#C62828` | Engine indicator, crashed state **[Proposed]** |

The values are **[Proposed]** starting points taken from the mockups. The dark theme was reviewed more closely than the light one.

## 3. Typography

| Role | Typeface | Notes |
|---|---|---|
| Chinese text | LXGW WenKai (霞鹜文楷) | **[Decided]** All Chinese, including labels and table headers |
| Latin text and numerals | Inter | **[Decided]** With tabular figures (`font-feature-settings: 'tnum'`) everywhere |

- The font stack lists Inter first and LXGW WenKai second, so Latin letters and digits come from Inter and Chinese falls through to WenKai. Reversing the order would hand the digits to WenKai, whose figures are uneven in width.
- No monospace typeface. Tabular figures give column alignment without the loose spacing of a monospace decimal point and percent sign.
- Bundle the original LXGW WenKai, which follows mainland glyph and punctuation conventions. The mockups load the "TC" build from Google Fonts because that is the only one hosted there; it covers Simplified characters but centres its punctuation, which the shipped app must not do.
- Both typefaces are under the SIL Open Font License and may be bundled with an AGPL application.
- Bundle size: M5 bundles a subset of LXGW WenKai (GB2312 plus every character of the `zh-CN` locale, about 1.6 MB per weight as WOFF2), with a test that the subset covers the locale (roadmap O6). Characters outside it fall back to the system Chinese font.
- **[Open]** WenKai at 11 px (table headers) is looser than a sans-serif would be. If it reads poorly in the real app, raise that tier by one size before changing typeface.

## 4. Main screen layout

Reference size 1440 × 900.

```
┌──────────────────────────────────────────────┬──────────────────────────────┐
│                                              │ game title ▾   ⏮ ◀ 38/247 ▶ ⏭ ● ⚙ │
│                                              ├──────────────────────────────┤
│                                              │ win-rate bar                 │
│                                              │ trend graph                  │
│                  board                       ├──────────────────────────────┤
│               (868 × 868)                    │ candidate moves              │
│                                              │                              │
│                                              ├──────────────────────────────┤
│                                              │ variations (only when any)   │
└──────────────────────────────────────────────┴──────────────────────────────┘
```

- The board is a square as tall as the window minus a 16 px margin on each side. **[Decided]**
- The panel takes the remaining width (about 540 px at the reference size) and runs the full height, flush with the window's right edge.
- There is no application top bar. **[Decided]** The controls that used to live there are the first row of the panel.
- How extra width is used on wider windows: the default layout splits its column into two once it is wider than 760 px. **[Decided in Phase 2 M1]** (P2 M1 design 5.2)
- Small-screen and touch layouts: a narrow arrangement for windows taller than wide or too narrow for the board, with tabs below the board. **[Decided in Phase 2 M1]** (P2 M1 design 5.5). The panel layouts and presets are in the same design, sections 5.1 to 5.3.

### 4.1 Panel header row

Left to right:

- **Game title**, with a chevron. Clicking it opens the **game menu**: 新建棋局 (19, 13 or 9 路), 打开棋谱…, 打开最近 and 另存为…. **[Decided in M6]** The game library stays closed in Phase 1; an earlier mockup with a permanent sidebar cost the board too much room. Since Phase 2 M2 it also holds 分析全局…, 清除分析结果 ▸ (本局面, 整局) and 终局点目. On macOS these also live in a menu-bar menu of their own, **分析**: 分析全局… (⌘⇧A), 停止全局分析, the two clears and 终局点目. 形势判断 (T) sits under 显示 on macOS and 视图 elsewhere. **[Decided in Phase 2 M2]**
- **Rules chip** beside the title: the rules and komi KataGo analyses with (`中国 7.5`), with an amber dot when they differ from the file's reading. Clicking it opens the game information and the analysis rules. **[Decided in M6]**
- **Navigation**: first move, previous, `38 / 247`, next, last move. In a narrow panel (under 500 px) the chip shows only the komi and the first and last buttons step aside, so the title keeps room. **[Decided in M6]** Under 600 px the chip and the navigation take a second row under the title, and under 760 px the 试下 and 已修改 chips take a row of their own, both scaled with the interface scale, so the title always shows: in the classic layout's 280 px column it had been squeezed to nothing (owner, 2026-11-25).
- **Engine indicator**: a green dot when analysis is running, and a hollow green ring when the position stopped at its visit limit. Clicking it pauses, resumes, or searches one more visit limit at the limit; Space does the same. Hovering it for 300 ms opens a card with the state, speed, visits, engine and network, and what a click does. **[Decided in M7]**
- **View** (视图), on Windows and in the browser only: 布局 and 截图. On macOS they live in the menu bar (显示 → 布局, 文件 → 导出图片), and the game menu keeps to the game everywhere. **[Decided in Phase 2 M1]** (owner, 2026-11-22)
- **Settings**.

There are no "review", "play" or "tsumego" mode tabs. **[Decided]** There are no "let the AI continue" or "pause analysis" buttons. **[Decided]**

The edit row directly below the header holds Try-out (V), Markup, Setup, Undo and Redo. Starting try-out shows 试下中 in the header. **[Decided in Phase 2 M3, P10]**

### 4.2 Win rate and trend

- **Win-rate bar**: a black segment and a white segment whose widths are the two win rates, across the full panel width. Each side's percentage is written inside its own segment, white on black and black on white. **[Decided]** The score lead (`领先 1.8 目`) sits in the leading side's segment beside its percentage, and hides when the segment cannot hold both. There is no uncertainty figure; the candidate table carries each move's lead. **[Decided in M7]**
- **Trend graph**: win rate and score lead are always drawn together, win rate against a left axis of 0–100% and score lead against a right axis in points. There is no switch between them. **[Decided]**
- There are no mistake bars. **[Decided in M7, after the first build]**
- A dashed vertical line marks the current move.
- The line under the graph carries the legend, 胜率 and 目差, and at its right end the black/white perspective toggle. There is no verdict line. **[Decided in M7]** Since Phase 2 M1 the toggle sets whose numbers the graph shows; the bar keeps Black on the left with both sides' numbers, and the discs and the table show the side to move (P2 M1 design 5.10).
- Moves without a result leave a gap in the lines; nothing bridges it. **[Decided in M7]**

### 4.3 Candidate table

Columns: rank chip, point, win rate, score lead, visits, the share of visits, difference from the best move. **[Decided]** Prior ("first instinct") and the continuation were tried and removed at the owner's request. The continuation is still reachable by hovering a candidate on the board.

- The rank chip uses the same styling as that candidate's disc on the board (section 5.3).
- The move actually played in the game is labelled in the last column (`实战 −3.3%`). With that column hidden, a 实战 tag marks its row instead. **[Decided in Phase 2 M2]**
- **Sorting:** a click on a column header sorts by it, a second click reverses it; ties keep KataGo's order, and the header menu returns to KataGo's order. **[Decided in Phase 2 M2]**
- **Columns:** the header's right-click menu shows or hides each column, and sets 候选点数量 and 变化长度. 计算量 carries its share of the position's visits as a thin bar (占比). 与最佳相比 is off by default. **[Decided in Phase 2 M2]**

### 4.4 Variations

- A standalone tree panel folds away when the game has no variations and appears with the first branch. In a tab group, the Variations tab stays available and shows “No variations yet” in the current language. **[Decided]**
- The tree follows the shape of its panel. Moves run left to right when the panel is wider than tall, and top to bottom otherwise. A variation takes the next free lane at its branch point. Every fifth main-line move is numbered.
- The current move has an accent ring.
- The first move of every line available from the current position carries a letter: A for the main line, then B, C and so on in the current sibling order. The same letters appear on the board (section 5.4).

## 5. Board

### 5.1 Surface

- A wooden board in a warm honey tone (`#DDB067` base) with a straight grain. **[Decided]** as a direction. Since Phase 2 M1 it is the default of four board and stone sets (honey, kaya, walnut, printed; P2 M1 design 5.7). It is a flat surface: the lit top edge and darker lower edge were removed after the M7 build. **[Decided, the owner's choice, 2026-11-25]** Since the Phase 2 UI polish the wood boards take their grain from CC0 photographs, with a faint light, a varnish sheen, a hairline rim within the outermost 2 CSS pixels and a shadow onto the window; a 木纹强度 setting sets the grain ([UI polish design](2026-11-25-p2-ui-polish-design.md), section 3). The printed board stays flat. Since the dark boards design there are six sets: two flat dark boards, 石墨 (Graphite) and 墨黑 (Ink), with flat stones, and a board chosen per theme, Honey in both by default ([dark boards design](2026-11-26-dark-boards-design.md)).
- Grid lines and star points in dark brown; coordinates (A–T without I, 1–19) in the margin on the top and left, unless hidden in settings, when the margin shrinks to a thin edge.
- The mockups build the grain from CSS gradients. Reviewed on screen it reads as a fairly even yellow panel with mechanical stripes. M5 replaced it with a procedural straight grain from summed value noise, generated once per size and pixel ratio from a fixed seed. **[Proposed]**

### 5.2 Stones

- Realistic rather than flat. **[Decided]**
- Black: matte slate, a small soft highlight toward the upper left.
- White: shell, a faint diagonal grain, inner shading at the lower edge to show curvature.
- Both cast two shadows from a light at the upper left: a tight contact shadow and a soft offset one. The contact shadow is what makes a stone sit on the board instead of floating.
- The last move is marked with a small dot in the centre of the stone. When the stone shows a move number, a small rimmed flag on the board at its upper left marks it instead ([last move flag design](2026-12-19-last-move-flag-design.md)).

### 5.3 Candidate moves

Candidates are paper-coloured discs carrying win rate over score lead. Quality is shown by weight, not by a colour per tier. **[Decided]** The owner rejected blue, green, and a filled red disc as clashing with the board, and approved paper discs with rings.

| Tier | Fill | Ring | Text |
|---|---|---|---|
| Best | `#FDF6E3` | 3.5 px cinnabar `#B8321F`, plus a drop shadow | `#2B1D0E`, bold |
| Close | `#FBF1D9` | 1.5 px cinnabar `#B8321F` | `#2B1D0E` |
| Doubtful | `#FBF1D9` at 85% | 1.5 px brown `#8A6A32` | `#4A3410` |
| Poor | `#FBF1D9` at 50% | 1 px brown at 60% | `#4A3410` |

- The move actually played in the game gets an additional 2.5 px dark outer ring on top of its tier. **[Decided]**
- Tier boundaries of 2 and 4 percentage points of win-rate loss are **[Proposed]**.
- **[Open]** Whether the best move's ring stays cinnabar. The owner disliked a filled cinnabar disc; the ring-only version has been shown and not objected to. A walnut-brown ring is the fallback.

### 5.4 Variation markers

When the current position has more than one recorded continuation, each one is marked on its intersection. **[Decided]**

- A small dark badge with a letter sits on the upper-right rim of the point, clear of the win-rate numbers of any candidate disc there.
- A continuation that is not among the engine's candidates also gets an empty outlined disc, so the letter is not floating over an empty intersection.
- A try-out continuation has an amber letter.
- Only continuations from the current position are marked. Branch points elsewhere in the game appear in the variation tree only.

## 6. Variation interaction

**Playing and previewing**

- Clicking an empty point plays a kept move. A matching continuation enters the existing line. A new move adds a variation. A click on a candidate plays there too. On touch, the first candidate tap previews it and the second plays it.
- Hovering a candidate previews its line. The wheel steps the preview. Enter has no action on it.
- Try-out (V) starts a temporary line. End try-out to discard the temporary moves and return to the starting node, or use Keep as branch on the line to save it with the record.

**Moving and editing**

- Click a letter badge or tree node to enter that line. Left or Up steps back, Right or Down steps forward, and `[` and `]` switch continuations. Escape closes the active menu or editor, leaves markup or setup, ends try-out, or returns to the branch point, in that order.
- The markup tools place triangles, squares, circles, crosses, letters and numbers on the current node without playing a move. Freehand strokes stay on screen and clear on navigation. **[Decided in Phase 2 M3, P11]**
- Every record edit supports undo and redo, including playing a move, promoting or deleting a branch, comments, markup, setup and game information. Navigating within the tree keeps the record unchanged.

**Menus**

Right-click or long-press to open the same menu with either input.

| Target | Actions |
|---|---|
| Kept tree node or continuation badge | Promote to main line, move up one place, delete the branch, delete this node and its descendants, edit the comment |
| Try-out node | End try-out and return to the starting move, or keep as a branch |
| Board stone during normal play | Go back to the move that placed it, or toggle move numbers. A left click leaves the position unchanged |
| Empty point during normal play | Try out here, pass, or place a mark |
| Stone during setup | Remove it or change its colour. Drag the stone to move it |

## 7. First-run engine setup

Setup uses the main screen's frame: the empty board on the left, the steps in the panel on the right. **[Decided]** When setup finishes, the panel becomes the analysis panel in place. An earlier version, a centred form on an empty page with everything on one screen, was rejected.

A four-segment progress line sits at the top of the panel on every step. Each step asks for one decision.

| Step | Content | Controls |
|---|---|---|
| 1. Hardware and backend | Under a small "本机硬件" label, four compact rows: graphics card, memory, operating system, driver, each a spinner while checking and a tick when found. Below them, once detection finishes, a radio list: CUDA, TensorRT, DirectML, OpenCL. Each row is a name and a tag of a few characters (`最快`, `启动较慢`, `免运行库`, `兼容性最好，最慢`). **[Decided 2026-11-20]** one page, replacing a detect step that advanced on its own | Next |
| 2. KataGo version | A list of releases, newest first: version and release date. The newest is selected and tagged `最新`. The chosen backend and platform are one small line under the title **[Decided]** that the step exists | Next |
| 3. Network | A list ranked by Elo: rank, name, Elo, release date. The top row is selected **[Decided]** | Import network file; Start install |
| 4. Install | One row per task: engine, runtime, network, test query. Done, already there, running with a percentage and a bar, waiting, or failed. A download shows its amount, total, speed and time left: "604 MB / 1000 MB（2 MB/s，还需 4 分钟）". **[Decided 2026-11-20]** no benchmark: the backend's default thread count, measured later from settings | Cancel |

- No explanatory paragraphs, no "recommended configuration" summary, no "recommended" badge. **[Decided]** The default option is simply preselected.
- The backend list depends on detected hardware (charter section 6.3). The four options above are what an NVIDIA card on Windows shows.
- The version step comes after the backend step because the available versions depend on the backend. **[Proposed]** At the time of writing the newest CUDA build is 1.18.2 while every other backend stops at 1.18.1, and 1.17.2 exists for TensorRT only. The list shows only versions that ship the chosen backend for the detected platform. The versions and dates in the mockup are real, read from the KataGo releases on 2026-11-19.
- Versions and networks already on disk carry a muted "已下载" (downloaded) tag. **[Decided 2026-11-20]**
- The network list comes from Aji's manifest, which is built from katagotraining.org. The names, ratings and dates in the mockup are real values read from that page on 2026-11-19.
- There is no download-source selector in the wizard. **[Decided 2026-11-20]** (M5): the owner set mirrors aside for now; the `downloadSource` setting remains for development.
- Every step has "暂不设置" (set up later) on the left of the footer, "取消" (cancel) when setup was opened again over a working engine. While a job runs, Cancel is the only control. The title row has a compact `中文 · EN` switch. When CUDA's licences have not been accepted, a licence panel comes before the install (M5 design 5.2).
- **[Decided 2026-11-19]** Which network is preselected: the top row, the highest-rated network on katagotraining.org that the chosen KataGo version can load, on every machine. There are no GPU tiers and no local measurement. On 2026-11-19 that is the transformer `kata1-tf3-b11c768-s12382M-d6533M`.
- **[Open]** The list has no size or speed column, because the source page publishes neither. Both should be added once the manifest carries them, since strength against speed is the real choice.
- Failure states are designed and built (M5 design 5.3, mockups `docs/design/mockups/m5/failure-states-v2.html`): A1 for an old driver (Retry first, the fallback second), A2 for other backend failures with a fallback (the fallback first), B when nothing else would help (Retry and Back), and D for an engine that crashes later, in the analysis panel.

## 8. Not designed yet

- The opened game library.
- Settings beyond M5's (`docs/design/mockups/m5/settings.html`: interface, analysis, engine, About). Changing backend or network after setup goes through the wizard again ("重新设置引擎"). The engine section's "搜索线程" line and its "测速" button run the benchmark in place (M5 design 5.4).
- The policy heatmap (removed from Aji, Phase 2 plan). Ownership, the position estimate and final scoring are designed in Phase 2 M2 (`docs/design/mockups/p2-m2/`); move-quality marks were dropped at the owner's request (2026-11-23).
- Playing against the AI.
- Layouts for windows wider or smaller than the reference size, and for touch.
- Error and empty states outside setup. The setup failures, the no-engine panel and the crashed engine are designed (M5).

## 9. Effect on the charter

- Charter section 7.9 lists light and dark themes under Phase 2. The design assumes both exist from Phase 1, because every colour is already a token.
- Bundled fonts add to the installer size estimated in charter section 4.
- Charter section 5 names Tailwind CSS and shadcn/ui. Nothing here conflicts with that, but the design uses few stock components; most of the screen is custom drawing.
