import { describe, expect, it } from 'vitest';
import { panelsOf, type Node, type PresetId } from './model';
import { presetLayout, wideDefaultLayout } from './presets';

function tabGroups(node: Node): string[][] {
  if (node.type === 'tabs') return [node.panels.map((p) => p.kind)];
  if (node.type === 'split') return node.children.flatMap(tabGroups);
  return [];
}

describe('live in the presets', () => {
  it('puts live last in the default tab group', () => {
    expect(tabGroups(presetLayout('default').root)).toEqual([
      ['candidates', 'swings', 'comments', 'tree', 'live'],
    ]);
  });

  it('puts live in the wide record group', () => {
    const groups = tabGroups(wideDefaultLayout().root);
    expect(groups.find((g) => g.includes('tree'))).toEqual(['tree', 'comments', 'live']);
  });

  it('leaves the other presets without live', () => {
    for (const id of ['classic', 'minimal', 'thinking', 'four'] as PresetId[]) {
      expect(panelsOf(presetLayout(id).root).map((p) => p.kind)).not.toContain('live');
    }
  });
});
