import { act, cleanup, render } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { candidate, play, subBoardHarness } from '../analysis/subBoardTesting';
import { resetViewStore, useViewStore } from '../analysis/viewStore';
import { COMMANDS } from '../commands/registry';
import { useModeStore } from '../edit/modeStore';
import { resetGameStore } from '../game/gameStore';
import { resetScoringStore, useScoringStore } from '../scoring/scoringStore';
import { MainBoard } from './MainBoard';

afterEach(() => {
  cleanup();
  resetGameStore();
  resetViewStore();
  resetScoringStore();
  useModeStore.setState({ mode: 'normal' });
});

const CANDIDATES = [candidate(0, 0.55, [play(15), play(16)]), candidate(1, 0.5, [play(14)])];

function mount() {
  const harness = subBoardHarness();
  render(<MainBoard rect={{ x: 0, y: 0, width: 400, height: 400 }} />, {
    wrapper: harness.wrapper,
  });
  harness.analyse(CANDIDATES);
  return harness;
}
const playBest = () => act(() => COMMANDS.get('analysis.playBest')!.run({} as never, 'down'));
const plays = (requests: { type: string }[]) => requests.filter((r) => r.type === 'gameEdit');

describe('下第一推荐点 (M4 shortcuts design 6.5)', () => {
  it('plays disc one', async () => {
    const { requests } = mount();
    await playBest();
    expect(plays(requests)).toEqual([
      { type: 'gameEdit', edit: { kind: 'play', mv: { type: 'play', x: 15, y: 3 } } },
    ]);
  });

  it('does nothing while the candidates are hidden', async () => {
    const { requests } = mount();
    act(() => useViewStore.setState({ hidden: true }));
    await playBest();
    expect(plays(requests)).toEqual([]);
  });

  it('does nothing in markup', async () => {
    const { requests } = mount();
    act(() => useModeStore.setState({ mode: 'markup' }));
    await playBest();
    expect(plays(requests)).toEqual([]);
  });

  it('does nothing while a line shows', async () => {
    const { requests } = mount();
    await act(async () => useViewStore.getState().setHover({ move: play(15), source: 'board' }));
    expect(document.querySelector('[data-board]')).toHaveAttribute('data-line', 'shown');
    await playBest();
    expect(plays(requests)).toEqual([]);
  });

  it('does nothing while scoring', async () => {
    const { requests } = mount();
    act(() => useScoringStore.setState({ starting: true }));
    await playBest();
    expect(plays(requests)).toEqual([]);
  });

  it('does nothing with no board', async () => {
    await playBest();
  });
});
