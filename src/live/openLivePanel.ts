import { useDeviceStore } from '../device/deviceStore';
import { useConsoleSheet } from '../engine/openConsole';
import { panelsOf, type PanelRef, sameRef } from '../layout/model';
import { selectTab, showPanel } from '../layout/ops';
import { currentLayout, setLayout } from '../layout/useLayout';

const LIVE: PanelRef = { kind: 'live' };

/**
 * 实时职业棋局: brings the live panel forward. In a wide window it comes to the front of its tab
 * group, or joins the layout first if it is hidden or was never there; in the narrow frame it
 * becomes the selected tab.
 */
export function openLivePanel(): void {
  const layout = currentLayout();
  const shown = panelsOf(layout.root).some((p) => sameRef(p, LIVE));
  if (useConsoleSheet.getState().narrow) {
    if (!shown) setLayout(showPanel(layout, LIVE));
    useDeviceStore.getState().update({ narrowTab: 'live' });
    return;
  }
  setLayout(selectTab(shown ? layout : showPanel(layout, LIVE), LIVE));
}
