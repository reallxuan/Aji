import { afterEach, beforeEach, expect, it } from 'vitest';
import { resetDeviceStore, useDeviceStore } from '../device/deviceStore';
import { useConsoleSheet } from '../engine/openConsole';
import { panelsOf, sameRef, type Layout, type Node, type PanelRef } from '../layout/model';
import { hidePanel, selectTab } from '../layout/ops';
import { presetLayout } from '../layout/presets';
import { currentLayout, resetLayoutDraft, setLayout } from '../layout/useLayout';
import { openLivePanel } from './openLivePanel';

const LIVE: PanelRef = { kind: 'live' };

beforeEach(() => {
  resetDeviceStore();
  resetLayoutDraft();
  useConsoleSheet.setState({ narrow: false });
});
afterEach(() => {
  resetDeviceStore();
  resetLayoutDraft();
  useConsoleSheet.setState({ narrow: false });
});

const shown = (layout: Layout) => panelsOf(layout.root).some((p) => sameRef(p, LIVE));

/** The tab group holding `live`, if any. */
function groupOf(node: Node): Extract<Node, { type: 'tabs' }> | null {
  if (node.type === 'tabs') return node.panels.some((p) => sameRef(p, LIVE)) ? node : null;
  if (node.type === 'split') {
    for (const child of node.children) {
      const found = groupOf(child);
      if (found) return found;
    }
  }
  return null;
}

it('selects live when it is a background tab', () => {
  setLayout(selectTab(presetLayout('default'), { kind: 'comments' }));
  openLivePanel();
  const layout = currentLayout();
  const group = groupOf(layout.root);
  expect(group && group.panels[group.active]).toEqual(LIVE);
  expect(layout.preset).toBe('default');
});

it('shows live when it is hidden', () => {
  setLayout(hidePanel(presetLayout('default'), LIVE));
  expect(shown(currentLayout())).toBe(false);
  openLivePanel();
  expect(shown(currentLayout())).toBe(true);
});

it('adds live to a custom layout that never had it', () => {
  const base = presetLayout('default');
  const without = hidePanel(base, LIVE);
  setLayout({ ...without, preset: 'custom', hidden: [] });
  expect(shown(currentLayout())).toBe(false);
  openLivePanel();
  expect(shown(currentLayout())).toBe(true);
});

it('selects the live tab in the narrow frame', () => {
  useConsoleSheet.setState({ narrow: true });
  const before = currentLayout();
  openLivePanel();
  expect(useDeviceStore.getState().settings.narrowTab).toBe('live');
  expect(currentLayout()).toEqual(before);
});
