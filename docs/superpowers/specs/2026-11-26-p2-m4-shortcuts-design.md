# Phase 2 M4 Design, part 2: The Shortcut Editor and Mouse Bindings

- Date: 2026-11-26
- Status: Approved by the owner on 2026-11-26. A builder check read it first; its eight questions are answered below as the author's calls.
- Plan: [Phase 2 plan](../plans/2026-11-21-phase-2-roadmap.md), section 6, M4, and section 4.2 (commands and input)
- Mockup: [shortcut editor](../../design/mockups/p2-m4/shortcuts.html)
- Builds on: [P2 M1 design](2026-11-21-p2-m1-layout-design.md) 5.11 (commands and the keymap); [Phase 2 audit](../../audits/phase-2-lizzieyzy-menu.md) ED17, UI7 and P2-G10
- Markers follow the charter: **[Decided]** by the owner, **[Proposed]** by the author, **[To verify]**.

Part 2 of three (part 1, engine profiles and the console, is built; part 3 is sessions).

## 1. Intent

The owner moves their daily reviews from LizzieYzy to Aji (the Phase 2 exit). Keys and mouse buttons are where a habit shows first, so Aji lets each device bind them as its user likes, and shows what is bound. It does not try to look like LizzieYzy out of the box.

## 2. Goals, non-goals, anti-goals

**Goals**

- A **快捷键** section in Settings: every command, its keys, adding a key by pressing it, removing one, restoring a row's defaults or all of them.
- **Mouse buttons in the same keymap** as keys: the right, middle, back and forward buttons on the main board.
- **Two new commands:** 下第一推荐点 (play the top candidate) and 按住时显示快捷键 (show the overview while held).
- **The overview** (快捷键一览): every bound command and its keys, shown while its key is held, or opened from Settings and the 视图 menu.
- **Labels follow the keymap:** a menu item or button that shows a key shows the key bound now.

**Non-goals**

- **No LizzieYzy preset.** **[Decided]** The owner binds what they want (2026-11-26). This replaces the preset in roadmap 4.2 and audit UI7.
- Binding the left button or the wheel: the left button plays and selects, and the wheel steps moves (M1).
- Key sequences (a key, then another), per-mode keymaps, and syncing a keymap between devices.

**Anti-goals**

- **The keys out of the box change.** **[Decided]** Today's defaults stay exactly as they are, and every new command starts with no key (owner, 2026-11-26).
- A key fires while typing in a field, or a binding leaves the user unable to get back: 全部恢复默认 is always there.

## 3. Constraints

- Every string in both locales; no "·" in any interface text, the mockup included.
- The keymap belongs to the device (`deviceSettings.keymap`), like the layout (roadmap 4.1). Nothing goes through the backend.
- On macOS the menu bar owns its accelerators (⌘O, ⌘S, ⇧⌘S, ⌘N, ⌘Z, ⇧⌘Z, ⇧⌘A; M1 5.11, P2 M2): it answers them before the page sees them.
- Every action has a touch path (roadmap 4.2).

## 4. What exists today

- `src/commands/registry.ts` names 38 commands, each with a label in both locales; `builtins.ts` gives each its `press` or `hold` behaviour.
- `src/commands/keymap.ts`: `defaultKeymap(os)` and `resolveKeymap(os, overrides)`. The overrides (`deviceSettings.keymap`, chord to command id) already reach the dispatcher, but nothing edits them, and an override cannot remove a default.
- `useKeyDispatcher` runs every key; `hold` commands end on release, on blur, and when a ⌘ or Ctrl chord starts.
- Right-click on the main board does something only in 标记 and 摆子 (the point's menu, or removing a mark); in analysis it does nothing.
- `GameMenu` and `ViewMenu` print fixed labels (⌘N, ⌘O, ⌘S, T); `EditRow` already looks its key up in the keymap.

## 5. Approaches

**Mouse buttons** (the owner picked A, 2026-11-26):

- **A. In the keymap.** 右键, 中键 and the side buttons are chords like keys; right-click to 上一手 is a binding. One editor, one conflict rule, one overview. *Picked.*
- **B. Separate settings** (右键：菜单或后退; 中键：无或下第一推荐点). Plainer, but two systems for the editor, the overview and the defaults, and every new mouse action needs a new setting.

**The LizzieYzy preset** (a button that adds LizzieYzy's keys where they do not clash) was offered and declined by the owner.

## 6. What is built

### 6.1 Chords

- A key chord stays as M1 wrote it: modifiers in a fixed order, then the key (`Shift+Mod+S`, `ArrowLeft`).
- **A mouse chord** uses the same modifiers and one of `MouseRight`, `MouseMiddle`, `MouseBack`, `MouseForward` (buttons 2, 1, 3 and 4). `Shift+MouseMiddle` is a chord.
- **Shown** with the platform's symbols: ⇧⌥⌘ on macOS, `Ctrl+Shift+` elsewhere; arrows as ← → ↑ ↓; mouse buttons in words (右键, 中键, 鼠标后退键, 鼠标前进键 / Right click, Middle click, Mouse back, Mouse forward). One function formats a chord everywhere: editor, overview, menus, buttons.

### 6.2 The stored keymap

- `deviceSettings.keymap` keeps only the differences from the defaults: chord → command id, or chord → `null` for a default removed.
- **[Proposed]** Reading: an entry naming no command, or a chord that is not well formed, is dropped on its own, not the whole map (today one bad value drops every override).
- `resolveKeymap` applies the entries on top of `defaultKeymap(os)`: `null` deletes the chord.
- One chord runs one command. A command may have several chords (← and ↑ both run 上一手).
- **[Proposed]** The stored type becomes `Record<string, string | null>`. No migration: an older store holds strings only, which still read the same.
- **[Proposed]** On macOS an entry for a menu-bar chord (6.3) is ignored, since the menu bar answers it first.
- **[Proposed]** A row "differs from the defaults" when its set of chords differs from its default set.

### 6.3 The 快捷键 section

- In Settings, after 引擎 (mockup 1). **[Proposed]**
- One row per command, grouped: 导航, 分析, 编辑, 视图, 文件, 引擎, 帮助, in the registry's order within a group.
- A row shows its chords as small keys with ×, then + and ↺. A dot after the name marks a row that differs from the defaults.
- **+** records: the next key or mouse button pressed in the panel (with its modifiers) becomes the chord. **[Proposed]** Esc or a click elsewhere cancels. These are never taken: Escape, Tab, a modifier alone, and the system's own (⌘Q, ⌘H, ⌘M on macOS; Alt+F4 elsewhere).
- **A chord already bound** asks first: "N 已用于「显示或隐藏手数」。改给「试下」后，「显示或隐藏手数」就没有这个键了。" with 取消 and 改给试下.
- **On macOS** the menu bar's chords show greyed with no ×. Those commands can still get other keys. **[Proposed]** The menu bar's chords are a constant mirrored from `menu.rs` (⌘O, ⌘S, ⇧⌘S, ⌘N, ⌘Z, ⇧⌘Z, ⇧⌘A, with ⌘Q among the system's), with a test that fails when the two drift. The page never sees those keys, so a recording that gets one is impossible; the constant is what greys them.
- **↺** restores the row; **全部恢复默认** (with a confirmation) clears every override. **查看全部快捷键** opens the overview. **[Proposed]** When ↺ would take back a default chord now bound to another command, it asks the same question as recording.
- **[Proposed]** While recording, a flag in the keymap store makes the dispatcher run nothing, so a recorded key does not also act.
- **[Proposed] On the phone** (the narrow arrangement on a touch-only device) the section lists the keys without + and ×, with the line 请在有键盘的设备上修改 / Change them on a device with a keyboard. A tablet with a keyboard is not narrow, so it can edit.

### 6.4 Mouse bindings on the board

- A mouse chord acts **on the main board** only; elsewhere the button does what it does today. **[Proposed]** A listener on the main board's element (`data-board`) turns a mouse button into a chord and hands it to the dispatcher, which runs it under the same rules as a key: the `main` scope, and nothing while recording.
- **[Proposed]** Only a mouse pointer counts (`pointerType === 'mouse'`), so a touch long press still opens its menu (M3). The chord runs on button down; a `hold` command lasts until button up, or blur.
- **The mode comes first.** In 标记 and 摆子 the right button keeps its menu or mark removal, whatever is bound. **[Proposed]** Everywhere else (analysis, try-out, scoring) a bound button runs its command, as its key would.
- With a binding on `MouseRight`, the browser menu never shows on the board; with none, right-click does what it does today.
- **[To verify]** That WKWebView and WebView2 deliver the back and forward buttons to the page (`button` 3 and 4). **[Proposed]** Checked by hand on the Mac at the exit check (Windows at Phase 2 acceptance); the result becomes a per-system constant. Until a system is checked, its side buttons are offered.

### 6.5 New commands

- **`analysis.playBest`, 下第一推荐点 / Play the top candidate:** plays the first candidate the board shows (disc 1), exactly as clicking that disc does, through the same edit path, so try-out and the variation rules apply. Scope `main`. Touch path: tapping the candidate twice (M3).
  - **[Proposed]** When no disc shows (candidates hidden with F, the line of a candidate shown instead, 标记, 摆子, scoring, or no analysis yet) it does nothing: hiding the candidates is for thinking alone, and playing a hidden move would defeat it.
  - **[Proposed]** `MainBoard` publishes "play disc 1" (or nothing) to a small store the command calls, since the shown discs and the edit path live there.
- **`help.shortcuts`, 按住时显示快捷键 / Show shortcuts while held:** a `hold` command. Held, it shows the overview; released, it hides it, as do blur and a ⌘ or Ctrl chord (the dispatcher's hold rules). From a button or menu (`down` with no `up`), the overview stays until Esc, a click, or the command again. Scope `always`.
  - **[Proposed]** The overview's open state is a flag in a small store. While it shows, Esc closes it and runs nothing else (not `nav.escape`).
- Both start with no key.

### 6.6 The overview

- A layer over the window (mockup 2): the title 快捷键一览, the line 在 设置 → 快捷键 中修改, and the bound commands in two columns by group, each with all its chords. Commands with no key are left out.
- Opened by `help.shortcuts`, by 查看全部快捷键 in Settings, and by 快捷键一览 in the 视图 menu: the in-page menu, and on macOS the native 显示 menu (a new item with no accelerator, sent to the page as the command). **[Proposed]**
- On the phone it is a sheet, like the console.

### 6.7 Labels follow the keymap

- `GameMenu`, `ViewMenu` and `EditRow` show the first chord bound now, formatted by 6.1, or none.
- The native macOS menu keeps its fixed accelerators (the menu bar owns them).

## 7. Testing

- Pure functions: chord formatting per system; parsing a stored keymap with bad entries; `resolveKeymap` with `null`; the conflict rule; which chords are refused.
- The editor: recording a key, a taken key and its question, ×, ↺, 全部恢复默认, the macOS menu chords greyed, and recording not running the key.
- The dispatcher: a mouse chord on the board runs its command; right-click in 标记 keeps the menu; a held button holds.
- The overview: open from a held key and release, from the menu and Esc; only bound commands listed.
- Labels: rebinding 显示或隐藏形势判断 changes the 视图 menu's label.

## 8. Left to the builder

- The exact group of each command, and the order inside 帮助 and 引擎.
- How the recording state looks beyond the mockup.
- Whether 全部恢复默认 asks in a dialog or inline.

## 9. Exit check

On the Mac in `pnpm tauri dev`, both themes, desktop and phone width:

- bind right-click to 上一手 and middle-click to 下第一推荐点, and use both on the board; right-click in 标记 still opens the menu;
- take N for 试下 and see the question; remove a default with × and see it gone from the overview and the menus; 全部恢复默认;
- bind a key to 按住时显示快捷键, hold it, release; open the overview from 视图;
- the mouse side buttons, if 6.4 found them delivered.

## 10. Built

Built on 2026-11-26 as designed; the plan's Status has the checks, the review and what is outstanding. Where the build differs from the sections above:

- **4.** Right-click on the main board already did something in analysis: it opens the point's menu (回到这一手, 在这里试下, 停一手, 标记). Following 6.4, a bound right button replaces that menu for the mouse in analysis and scoring; Shift or Ctrl with the right button, a touch long press, or leaving the button unbound keep it.
- **6.3.** On macOS the menu bar's keys show greyed on their own rows (打开棋谱… shows ⌘O) and in the overview, though the keymap never holds them there. Both questions and 全部恢复默认 are dialogs. A modifier pressed alone while recording is waited past. The section is read-only in the narrow arrangement when no pointer is fine.
- **6.5.** 下第一推荐点 plays the candidate ranked 1, which is not always the first shown (the record's 实战 move can be listed too). 按住时显示快捷键 pressed again closes the overview.
- **6.6.** The overview is a layer that takes no focus, so a held key's release still reaches Aji. Opened from a menu, it takes every key but Esc and its own while it shows. On the phone it rises from the bottom, like the console.
- **6.7.** The in-page menus show the menu bar's keys on macOS as before, through the same lookup; the fixed `shortcut()` helper is gone.
- **Held keys.** A held command ends by its physical key, so a chord whose modifier comes up first still ends, and ⌘ or Ctrl going up ends any hold (macOS keeps a key's release to itself while ⌘ is down).
