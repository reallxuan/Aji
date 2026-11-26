# Phase 2 M4 Part 2: The Shortcut Editor and Mouse Bindings Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let each device bind keys and mouse buttons to Aji's commands in Settings, show what is bound in an overview, and add two commands (play the top candidate, show shortcuts while held), with today's keys unchanged and new commands unbound.

**Architecture:**
- **`src/commands`** gains mouse chords, chord formatting, the editing rules (bind, unbind, restore, conflicts, refused chords) as pure functions over the stored overrides, and a small keymap store for the recording flag. The dispatcher also takes mouse chords from the main board.
- **The interface** adds the 快捷键 section in Settings, the overview layer, and two commands. Menus and buttons read their key labels from the keymap.
- **`src-tauri`** adds one item to the macOS 显示 menu. No protocol change.

**Tech Stack:** React 19, Zustand 5, radix-ui, i18next, Vitest with Testing Library; Rust (Tauri 2 menu). No new dependency.

**Spec:** [M4 part 2 design](../specs/2026-11-26-p2-m4-shortcuts-design.md), approved by the owner on 2026-11-26. Mockup: [`docs/design/mockups/p2-m4/shortcuts.html`](../../design/mockups/p2-m4/shortcuts.html). Section numbers below (6.3 and so on) are the design's.

**Status:** Built on 2026-11-26, except the items under Outstanding.
- **Checks.** On the Mac: `cargo fmt --check`, clippy with `-D warnings`, 995 Rust tests, `pnpm lint`, `pnpm typecheck`, 1,163 TypeScript tests. No new dependency.
- **Browser** (`pnpm dev`, `?scenario=analysing`, 1440 × 900, dark, English): the section and its groups, recording N for 试下 and its question, the key moving off 显示或隐藏手数, the overview from 查看全部快捷键 and Esc, a right click recorded for 上一手, and a bound right click on the board stepping back with no menu.
- **Final review.** A fresh review of the whole branch found nothing critical and two important issues, each fixed with a test that failed first:
  - a held command bound to a chord with a modifier stuck when the modifier came up first, and a held Ctrl chord ended on its own key repeats (holds are now keyed by the physical key, last through repeats, and end when ⌘ or Ctrl goes up);
  - with the overview opened from a menu, board keys (Delete, the arrows) still acted unseen behind it (it now takes every key but Esc and its own).
- **Deferred minors** (for Phase 2 planning):
  - ↺ asks about one taken chord only, so a second command can lose a key unasked;
  - with Settings open and the right button bound to a board command, a right click on the board gives neither the command nor the point menu;
  - a middle or right click inside the point menu runs the bound chord;
  - while picking a new point for the last move, a bound right click runs its command instead of cancelling;
  - CapsLock, AltGraph, dead keys and the input method's `Process` can be recorded;
  - recording Space does not swallow its key-up, which may press a focused button;
  - macOS's predefined menu keys (⌘C, ⌘V, ⌘X, ⌘A, ⌘W, ⌃⌘F) are neither greyed nor refused;
  - `pointercancel` does not end a button hold;
  - a phone in landscape is not the narrow arrangement, so + waits for a key it cannot get (a click cancels);
  - a hand-written stored chord in the wrong order shows but never fires;
  - opened from the native menu over a dialog, the overview may sit under it.
- **Outstanding:**
  - the native Mac check (design 9), including 显示 → 快捷键一览 and whether the mouse back and forward buttons reach the page (design 6.4), skipped on the owner's word to keep building;
  - the phone width in the browser.

## Global Constraints

- Everything from Phase 1 and Phase 2 M1 to M4 part 1 still holds: interface text in both locales (`src/locales/zh-CN.json`, `src/locales/en.json`); no "·" in interface text (`src/i18n/parity.test.ts`); Conventional Commits ending `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; no new dependency.
- **Defaults unchanged:** `defaultKeymap(os)` returns exactly what it returns today, and `analysis.playBest` and `help.shortcuts` have no default chord (design 2, owner).
- **No LizzieYzy preset**, no binding of the left button or the wheel (design 2).
- The keymap is per device (`deviceSettings.keymap`); nothing goes through the backend except the macOS menu item (design 3).
- Work in `/Users/zepher/personal/Aji/.claude/worktrees/p2-m4-engines` on `feat/p2-m4-shortcuts` (the owner allowed this worktree for M4). Push or merge only when the owner asks.

## Review Focus

1. **A key typed in a text field** (a profile rename, the console query, a comment) runs no command even when bound, and recording a chord in the editor never takes a key typed in a field. (Tasks 2, 5)
2. **A stored keymap with entries a later or earlier Aji does not know** (an unknown command id, a malformed chord, a number) keeps every other override. (Task 1)
3. **A touch long press on the board with `MouseRight` bound** still opens the 标记 or 摆子 menu, and never runs the bound command. (Task 2)
4. **A mouse button released off the board, or the window losing focus, while a hold command is held by a button** ends the hold: no stuck 按住时隐藏候选 or overview. (Task 2)
5. **Esc while the overview shows** closes it and runs nothing else, even with `nav.escape` able to leave try-out. (Task 4)

---

### Task 1: Chords and the stored keymap

**Files:**
- Modify: `src/commands/keymap.ts`, `src/device/deviceSettings.ts`, `src/edit/EditRow.tsx` (moves `useKeyFor` out)
- Create: `src/commands/keymapEdits.ts`, `src/commands/useChordFor.ts`
- Test: `src/commands/keymap.test.ts` (create), `src/commands/keymapEdits.test.ts`, `src/device/deviceSettings.test.ts`

**Interfaces:**
- Produces:
  - `type Overrides = Record<string, string | null>` (in `keymap.ts`), the stored shape; `DeviceSettings.keymap: Overrides`.
  - `MOUSE_BUTTONS: Record<number, 'MouseMiddle' | 'MouseRight' | 'MouseBack' | 'MouseForward'>` = `{1: 'MouseMiddle', 2: 'MouseRight', 3: 'MouseBack', 4: 'MouseForward'}`.
  - `mouseChordOf(event: MouseEvent, os: OsKind | null): string | null` — the modifiers as `chordOf` writes them, then the button's name; `null` for button 0.
  - `resolveKeymap(os, overrides: Overrides): Map<string, CommandId>` — `null` deletes a chord; unknown ids and malformed chords are skipped one by one; on macOS an entry for a `MENU_BAR_CHORDS` chord is skipped (design 6.2).
  - `MENU_BAR_CHORDS: ReadonlySet<string>` = `Mod+O`, `Mod+S`, `Shift+Mod+S`, `Mod+N`, `Mod+Z`, `Shift+Mod+Z`, `Shift+Mod+A` (macOS only).
  - `refusal(chord: string, os: OsKind | null): 'menuBar' | 'reserved' | null` — `menuBar` for `MENU_BAR_CHORDS` on macOS; `reserved` for `Escape`, `Tab`, a bare modifier (`Shift`, `Control`, `Alt`, `Meta`), `Mod+Q`, `Mod+H`, `Mod+M` on macOS, `Alt+F4` elsewhere.
  - `formatChord(chord: string, os: OsKind | null, t: TFunction): string` — macOS: `⇧⌥⌘⌃` glyphs joined with no separator (`⇧⌘S`); elsewhere `Ctrl+Shift+S`; `ArrowLeft/Right/Up/Down` as `← → ↑ ↓`; mouse names from `shortcuts.mouse.*`.
  - In `keymapEdits.ts`: `chordsFor(keymap, id): string[]` (in map order), `owner(keymap, chord): CommandId | null`, `bind(overrides, os, chord, id): Overrides`, `unbind(overrides, os, chord): Overrides`, `restore(overrides, os, id): Overrides`, `restoreTakes(overrides, os, id): Array<{ chord: string; from: CommandId }>`, `differs(overrides, os, id): boolean`. Each returns the smallest overrides: an entry equal to the default is dropped.
  - `useChordFor(id: CommandId): string | null` — the first chord bound now, formatted (moved from `EditRow`'s `useKeyFor`, which now uses it).

- [ ] **Step 1: Write the failing tests**
  - `keymap.test.ts`:
    - `mouse_chords_carry_modifiers`: `mouseChordOf({button: 1, shiftKey: true}, 'windows') === 'Shift+MouseMiddle'`; button 0 → `null`.
    - `null_removes_a_default`: `resolveKeymap('windows', { ArrowUp: null }).has('ArrowUp') === false`, and `ArrowLeft` still maps to `nav.previous`.
    - `bad_entries_are_dropped_one_by_one`: `{ F: 'nope', '': 'nav.next', X: 'nav.next' }` keeps `X` only.
    - `menu_bar_entries_are_ignored_on_macos`: `resolveKeymap('macos', { 'Mod+O': 'nav.next' }).has('Mod+O') === false`; `resolveKeymap('windows', { 'Mod+O': 'nav.next' }).get('Mod+O') === 'nav.next'`.
    - `defaults_are_unchanged`: snapshot of `defaultKeymap('macos')` and `defaultKeymap('windows')` against today's lists (copy them into the test).
    - `menu_bar_chords_match_menu_rs`: read `src-tauri/src/platform/menu.rs` with `fs`, collect every `.accelerator("...")`, map `CmdOrCtrl` → `Mod`, and expect the set to equal `MENU_BAR_CHORDS` plus `Mod+Q`.
    - `refused_chords`: `refusal('Escape', 'macos') === 'reserved'`, `refusal('Mod+O', 'macos') === 'menuBar'`, `refusal('Mod+O', 'windows') === null`, `refusal('Alt+F4', 'windows') === 'reserved'`.
    - `formats_per_system`: `formatChord('Shift+Mod+S', 'macos', t) === '⇧⌘S'`, `'Ctrl+Shift+S'` on windows, `ArrowLeft` → `←`, `MouseRight` → `右键` (zh-CN).
  - `keymapEdits.test.ts`:
    - `binding_a_taken_chord_moves_it`: `bind({}, 'windows', 'N', 'edit.tryout')` gives `{ N: 'edit.tryout' }`, and `owner` of `N` is `edit.tryout`.
    - `unbinding_a_default_stores_null_and_rebinding_it_clears_it`: `unbind({}, os, 'ArrowUp')` → `{ ArrowUp: null }`; `bind` of `ArrowUp` back to `nav.previous` → `{}`.
    - `restore_brings_back_a_row_and_says_what_it_takes`: after `bind({}, os, 'V', 'view.moveNumbers')`, `restoreTakes(overrides, os, 'edit.tryout')` is `[{ chord: 'V', from: 'view.moveNumbers' }]` and `restore` gives `{}`.
    - `differs_compares_chord_sets`: `differs({ ArrowUp: null }, os, 'nav.previous') === true`; `differs({}, os, 'nav.previous') === false`.
  - `deviceSettings.test.ts`: `keeps_good_keymap_entries_and_null`: `{ keymap: { A: 'nav.next', B: null, C: 3 } }` reads as `{ A: 'nav.next', B: null }`. Change the existing `keymap: { a: 3 }` case to expect the bad entry dropped, not the whole map.

- [ ] **Step 2: Run them and watch them fail**

Run: `pnpm vitest run src/commands src/device`
Expected: FAIL (`mouseChordOf`, `formatChord`, `keymapEdits` missing; `null` rejected).

- [ ] **Step 3: Implement** the functions above. `parseKeymap` keeps each entry whose value is a string or `null`. `useChordFor` reads `os` from `useOs()` and overrides from `useDeviceStore`, and formats with the `t` from `useTranslation()`.

- [ ] **Step 4: Run the tests and the suite**

Run: `pnpm vitest run src/commands src/device src/edit && pnpm typecheck`
Expected: PASS.

- [ ] **Step 5: Commit** — `feat: mouse chords, chord labels and keymap edits`

---

### Task 2: Mouse chords on the board, and recording quiet

**Files:**
- Create: `src/commands/keymapStore.ts`
- Modify: `src/commands/useKeyDispatcher.ts`, `src/layout/MainBoard.tsx`, `src/board/BoardCanvas.tsx`
- Test: `src/commands/useKeyDispatcher.test.tsx`, `src/layout/MainBoard.test.tsx` (or the board's existing test file that mounts `MainBoard`)

**Interfaces:**
- Consumes: `mouseChordOf`, `resolveKeymap` (Task 1).
- Produces:
  - `useKeymapStore: { recording: boolean; setRecording(on: boolean): void }`.
  - `runChord(chord: string, phase: Phase): boolean` (exported from `useKeyDispatcher.ts`) — looks the chord up in the live keymap under the same rules as a key (scope `main`, nothing while `recording`); returns whether a command ran. A `down` for a hold command records it so `releaseChord(chord)` or blur ends it.
  - `releaseChord(chord: string): void`.

- [ ] **Step 1: Write the failing tests**
  - Dispatcher: `nothing_runs_while_recording` (`useKeymapStore.setState({ recording: true })`, press `ArrowRight`, no navigation); `a_mouse_chord_runs_its_command` (`runChord('MouseRight', 'down')` with `{ MouseRight: 'nav.previous' }` navigates back); `a_held_button_ends_on_blur` (`{ MouseMiddle: 'candidates.peek' }`, `runChord('MouseMiddle','down')` then window `blur` → `useViewStore.getState().held === false`).
  - Board: `a_bound_right_click_steps_back` (pointerdown with `button: 2`, `pointerType: 'mouse'` on `[data-board]` in normal mode → `nav.previous` ran, and the `contextmenu` event is default-prevented); `right_click_in_markup_keeps_the_menu` (mode `markup`: the point menu opens, no navigation); `a_touch_long_press_never_runs_a_mouse_chord` (Review Focus 3: `pointerType: 'touch'` long press with `MouseRight` bound opens the menu in `markup`, no navigation); `release_off_the_board_ends_a_hold` (Review Focus 4: `pointerdown` button 1 on the board, `pointerup` on `window` → hold ended).
  - `a_field_key_runs_nothing_even_when_bound` (Review Focus 1): bind `A` to `nav.next`, type `A` in an `<input>`, no navigation.

- [ ] **Step 2: Run them and watch them fail**

Run: `pnpm vitest run src/commands/useKeyDispatcher.test.tsx src/layout`
Expected: FAIL.

- [ ] **Step 3: Implement**
  - The dispatcher keeps a module-level reference to its live state so `runChord` and `releaseChord` use the same keymap, context and `held` map as keys; `onDown` returns early while `recording`.
  - `MainBoard`'s `[data-board]` element gets `onPointerDown` (mouse only, `button` 1 to 4, not 2 while mode is `markup` or `setup`) → `runChord`; a ran chord calls `preventDefault`. On `pointerdown` it adds a one-shot `window` `pointerup` listener that calls `releaseChord`. Middle-button autoscroll is prevented when a chord ran.
  - `BoardCanvas`'s `onContextMenu` stays as it is; `MainBoard` prevents the browser menu (`onContextMenu` default-prevented) when `MouseRight` (with its modifiers) is bound and the mode is not `markup` or `setup`.

- [ ] **Step 4: Run the tests and the suite**

Run: `pnpm vitest run src/commands src/layout src/board && pnpm typecheck`
Expected: PASS.

- [ ] **Step 5: Commit** — `feat: bind mouse buttons on the board`

---

### Task 3: Play the top candidate

**Files:**
- Create: `src/analysis/playTopStore.ts`
- Modify: `src/commands/registry.ts`, `src/commands/builtins.ts`, `src/layout/MainBoard.tsx`, both locale files
- Test: `src/commands/registry.test.ts`, `src/layout/MainBoard.test.tsx`

**Interfaces:**
- Produces: `usePlayTopStore: { playTop: (() => void) | null; set(playTop: (() => void) | null): void }`; command id `analysis.playBest` (press, scope `main`, no default chord). Labels: `commands.analysis.playBest` = 下第一推荐点 / Play the top candidate.

- [ ] **Step 1: Write the failing tests**
  - `registry.test.ts`: `analysis_play_best_has_no_default_key` (absent from `defaultKeymap` on both systems).
  - Board: `play_best_plays_disc_one` (analysis with candidates, run `analysis.playBest`, an `edit` request plays disc 1's point); `play_best_does_nothing_while_hidden` (`useViewStore.setState({ hidden: true })`, no request); `play_best_does_nothing_in_markup`, `…_while_a_line_shows` and `…_while_scoring`.

- [ ] **Step 2: Run them and watch them fail**

Run: `pnpm vitest run src/commands/registry.test.ts src/layout`
Expected: FAIL.

- [ ] **Step 3: Implement** — `MainBoard` publishes `() => playCandidate(discs[0].move)` while `line === null` and `discs.length > 0`, else `null` (an effect, cleared on unmount); the command calls `usePlayTopStore.getState().playTop?.()`.

- [ ] **Step 4: Run the tests and the suite**

Run: `pnpm vitest run src/commands src/layout src/i18n && pnpm typecheck`
Expected: PASS.

- [ ] **Step 5: Commit** — `feat: a command that plays the top candidate`

---

### Task 4: The shortcut overview

**Files:**
- Create: `src/commands/ShortcutsOverview.tsx`, `src/commands/overviewStore.ts`
- Modify: `src/commands/registry.ts`, `src/commands/builtins.ts`, `src/App.tsx`, `src/panel/ViewMenu.tsx`, `src/game/actions.ts` (menu command `shortcuts`), `src/platform/files.ts` (`MenuCommand` gains `'shortcuts'`), `src-tauri/src/platform/mod.rs` (`MenuAction::Shortcuts`, id `shortcuts`), `src-tauri/src/platform/menu.rs` (item after 形势判断 in 显示, label 快捷键一览 / Shortcuts, no accelerator), both locale files
- Test: `src/commands/ShortcutsOverview.test.tsx`, the menu tests in `menu.rs` (`both_languages_label_…`, ids round trip)

**Interfaces:**
- Consumes: `chordsFor`, `formatChord` (Task 1), `runChord` hold rules (Task 2).
- Produces: `useOverviewStore: { open: boolean; held: boolean; show(held: boolean): void; hide(): void; toggle(): void }`; command `help.shortcuts` (kind `hold`, scope `always`, no default chord): `down` → `show(true)`, `up` → `hide()` when `held`. A menu or button calls `toggle()`. Labels: `commands.help.shortcuts` = 按住时显示快捷键 / Show shortcuts while held; `shortcuts.overview.title` = 快捷键一览 / Shortcuts; `shortcuts.overview.hint` = 在 设置 → 快捷键 中修改 / Change them in Settings → Shortcuts; `menu.shortcuts` = 快捷键一览 / Shortcuts.

- [ ] **Step 1: Write the failing tests**
  - `lists_only_bound_commands_by_group`: with `{}` 上一手 shows `← ↑` under 导航; with `{ ArrowLeft: null, ArrowUp: null }` the 上一手 row is absent; 下第一推荐点 (unbound) is absent.
  - `held_key_shows_and_release_hides` (bind `X`, keydown shows the layer, keyup hides it).
  - `menu_toggle_stays_until_esc`; `esc_closes_without_running_escape` (Review Focus 5: in try-out with the overview open, Esc closes it and try-out is still on).
  - `the_view_menu_opens_it` (in-page 视图 → 快捷键一览).
  - Rust: the existing label and id tests extended with `Shortcuts`.

- [ ] **Step 2: Run them and watch them fail**

Run: `pnpm vitest run src/commands && cargo test -p aji menu`
Expected: FAIL.

- [ ] **Step 3: Implement** — a fixed layer over the window (mockup 2: two columns, groups as Task 5's `GROUPS`), a bottom sheet in the narrow arrangement; it closes on a click and on Esc, catching Esc in a capture-phase listener that stops it reaching the dispatcher.

- [ ] **Step 4: Run the tests and the suite**

Run: `pnpm vitest run src && cargo test -p aji`
Expected: PASS.

- [ ] **Step 5: Commit** — `feat: the shortcut overview`

---

### Task 5: The 快捷键 section in Settings

**Files:**
- Create: `src/settings/ShortcutsSection.tsx`, `src/commands/groups.ts`
- Modify: `src/settings/SettingsPanel.tsx` (the section after 引擎), both locale files
- Test: `src/settings/ShortcutsSection.test.tsx`

**Interfaces:**
- Consumes: Task 1's edits and labels, `useKeymapStore` (Task 2), `useOverviewStore.toggle` (Task 4).
- Produces: `GROUPS: Array<{ key: 'nav' | 'analysis' | 'edit' | 'view' | 'file' | 'engine' | 'help'; ids: CommandId[] }>` — by id prefix: `nav.*` → nav; `analysis.*`, `candidates.*`, `estimate.*`, `scoring.*` → analysis; `edit.*` → edit; `view.*`, `replay.*` → view; `file.*` → file; `engine.*` → engine; `help.*` → help; registry order inside each.
- Copy (zh-CN / en), keys under `settings.shortcuts`:
  - `title` 快捷键 / Shortcuts; `note` 点 + 后按下想用的键或鼠标键。按键只在这台设备上生效。 / Press + then the key or mouse button you want. Keys apply on this device only.
  - `groups.nav` 导航 / Navigation, `analysis` 分析 / Analysis, `edit` 编辑 / Editing, `view` 视图 / View, `file` 文件 / File, `engine` 引擎 / Engine, `help` 帮助 / Help
  - `recording` 按下按键… / Press a key…; `add` 添加按键 / Add a key; `remove` 移除 {{chord}} / Remove {{chord}}; `restore` 恢复默认 / Restore defaults; `changed` 已修改 / Changed; `none` 无 / None
  - `taken` {{chord}} 已用于「{{other}}」。 / {{chord}} is used by “{{other}}”.; `takenDetail` 改给「{{name}}」后，「{{other}}」就没有这个键了。 / Given to “{{name}}”, “{{other}}” loses this key.; `give` 改给{{name}} / Give to {{name}}; `cancel` 取消 / Cancel
  - `menuBar` 这个键属于菜单栏。 / This key belongs to the menu bar.; `reserved` 这个键不能用作快捷键。 / This key cannot be a shortcut.
  - `restoreAll` 全部恢复默认 / Restore all defaults; `restoreAllBody` 所有快捷键都会恢复为默认。 / Every shortcut goes back to its default.; `viewAll` 查看全部快捷键 / Show all shortcuts
  - `touchOnly` 请在有键盘的设备上修改 / Change them on a device with a keyboard
  - `shortcuts.mouse.MouseRight` 右键 / Right click, `MouseMiddle` 中键 / Middle click, `MouseBack` 鼠标后退键 / Mouse back, `MouseForward` 鼠标前进键 / Mouse forward

- [ ] **Step 1: Write the failing tests**
  - `lists_every_command_in_its_group` (38 + 2 rows; 导航 first).
  - `records_a_key` (+ on 试下, press `K`, the row shows `K`, `deviceSettings.keymap` is `{ K: 'edit.tryout' }`, and `K` ran no command).
  - `a_taken_key_asks_first` (press `N` on 试下: the question names 显示或隐藏手数; 取消 changes nothing; 改给试下 moves it).
  - `esc_cancels_recording`; `a_click_elsewhere_cancels_recording`.
  - `remove_and_restore_a_row` (× on ↑ of 上一手 → dot shown, ↑ gone; ↺ → back, no dot).
  - `restore_asks_when_it_takes_a_key` (`V` given to 显示或隐藏手数, ↺ on 试下 asks).
  - `restore_all_asks_then_clears`.
  - `menu_bar_keys_are_greyed_on_macos` (os `macos`: 打开棋谱… shows `⌘O` with no ×; recording `Mod+O` says it belongs to the menu bar; os `windows`: `Ctrl+O` has ×).
  - `a_mouse_button_records` (pointerdown `button: 1` while recording → `中键`).
  - `touch_only_is_read_only` (the narrow arrangement, width < `PHONE_WIDTH`, and `matchMedia('(any-pointer: fine)')` false: no + or ×, the 请在有键盘的设备上修改 line; wide with the same pointer: editable).
  - `typing_in_another_field_is_not_recorded` (Review Focus 1: recording on, a keydown whose target is an `<input>` elsewhere is ignored).
  - `view_all_opens_the_overview`.

- [ ] **Step 2: Run them and watch them fail**

Run: `pnpm vitest run src/settings/ShortcutsSection.test.tsx`
Expected: FAIL.

- [ ] **Step 3: Implement** per design 6.3 and mockup 1. Recording listens on `window` in the capture phase while `useKeymapStore.recording` is on; it takes the first keydown not in a field (refusing per `refusal`) or pointerdown with button 1 to 4 inside the section, and ends on Esc, a click elsewhere, or a take. Writes go through `useDeviceStore.getState().update({ keymap })`.

- [ ] **Step 4: Run the tests and the suite**

Run: `pnpm vitest run src && pnpm typecheck && pnpm lint`
Expected: PASS.

- [ ] **Step 5: Commit** — `feat: edit shortcuts in Settings`

---

### Task 6: Labels follow the keymap

**Files:**
- Modify: `src/panel/GameMenu.tsx`, `src/panel/ViewMenu.tsx`
- Test: `src/panel/GameMenu.test.tsx`, `src/panel/ViewMenu.test.tsx` (create if absent)

**Interfaces:** Consumes `useChordFor` (Task 1).

- [ ] **Step 1: Write the failing tests** — `the_estimate_item_shows_its_bound_key` (`{ T: null, E: 'estimate.toggle' }` → 形势判断 shows `E`; with `{ T: null }` it shows none); `the_open_item_follows_a_rebind_on_windows` (`{ 'Mod+O': null, 'Mod+P': 'file.open' }` → `Ctrl+P`).

- [ ] **Step 2: Run them and watch them fail** — `pnpm vitest run src/panel` → FAIL.

- [ ] **Step 3: Implement** — every `DropdownMenuShortcut` reads `useChordFor` of its command (`file.new19`, `file.open`, `file.save`, `file.saveAs`, `estimate.toggle`), rendering nothing for `null`; on macOS the native menu still shows its fixed accelerators and the in-page menu does not show (as today).

- [ ] **Step 4: Run the tests and the suite** — `pnpm vitest run src && pnpm typecheck` → PASS.

- [ ] **Step 5: Commit** — `feat: menu labels follow the keymap`

---

### Task 7: Exit check, documents and the Status

**Files:**
- Modify: the design (a **Built** section), this plan's Status, `docs/superpowers/plans/2026-11-21-phase-2-roadmap.md` (4.2: the preset dropped by the owner on 2026-11-26), `docs/audits/phase-2-lizzieyzy-menu.md` (UI7, ED17, P2-G10 dispositions)

- [ ] **Step 1: Full checks** — `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm lint`, `pnpm typecheck`, `pnpm test`. Expected: all pass.
- [ ] **Step 2: Browser** (`pnpm dev`, `?scenario=analysing`, 1440 × 900 and 375 × 812, both themes, zh-CN and en): the section, recording, a taken key, ×, ↺, 全部恢复默认, the overview held and from 视图, a bound right click and middle click on the board, right click in 标记. Screenshot each.
- [ ] **Step 3: Native Mac** (`pnpm tauri dev`, design 9): the same, the 显示 → 快捷键一览 item, and whether the mouse side buttons arrive (record the answer in the design, 6.4).
- [ ] **Step 4: Final review** — the whole-branch review per executing-plans, then fixes with TDD.
- [ ] **Step 5: Documents and commit** — `docs: record M4 shortcuts`.
