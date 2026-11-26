import { useHasVariations } from '../game/treeStore';
import { layoutFrame } from './frameGeometry';
import type { Layout } from './model';
import { panelMinSize } from './registry';
import { useLayout } from './useLayout';
import { useWindowSize } from './useWindowSize';

/**
 * The layout as the frame draws it in this window: the untouched default may be in its wide
 * form. Changes made from a menu start from it, as a drag does, so what was drawn is what changes.
 */
export function useDrawnLayout(): {
  drawn: Layout;
  setLayout(next: Layout): void;
} {
  const branches = useHasVariations();
  const { width, height } = useWindowSize();
  const { layout, setLayout } = useLayout();
  return {
    drawn: layoutFrame(layout, width, height, panelMinSize, branches).layout,
    setLayout,
  };
}
