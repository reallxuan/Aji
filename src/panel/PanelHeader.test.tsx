import { act, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { useDeviceStore } from '../device/deviceStore';
import { DEFAULT_DEVICE_SETTINGS } from '../device/deviceSettings';
import { resetGameStore } from '../game/gameStore';
import { renderWithGame } from '../game/renderWithGame';
import { makeSnapshot } from '../game/testing';
import { PanelSizeContext } from '../layout/usePanelWidth';
import { resetProfileStore, useProfileStore } from '../engine/profileStore';
import { PanelHeader } from './PanelHeader';

afterEach(() => {
  resetGameStore();
  resetProfileStore();
  useDeviceStore.getState().update({ interfaceScale: DEFAULT_DEVICE_SETTINGS.interfaceScale });
});

const TITLE = 'Samsung Cup final, game two';

async function mount(width: number, editing = false) {
  renderWithGame(
    <PanelSizeContext.Provider value={{ width, height: 200 }}>
      <PanelHeader />
    </PanelSizeContext.Provider>,
    {
      os: 'windows',
      language: 'en',
      snapshot: makeSnapshot({ name: TITLE, ...(editing && { tryout: 0, changed: true }) }),
    },
  );
  await act(async () => {});
}

/** The header row holding the control named `name`. */
const rowOf = (name: string) =>
  screen
    .getByRole('button', { name })
    .closest('[data-header-row]')
    ?.getAttribute('data-header-row');

describe('PanelHeader', () => {
  it('a wide panel keeps the title, the rules and the moves on one row', async () => {
    await mount(640);
    expect(rowOf(TITLE)).toBe('main');
    expect(rowOf('Previous move')).toBe('main');
    expect(rowOf('Chinese 7.5')).toBe('main');
  });

  // The classic layout's right column can be 280 px: beside the rules, the moves, the engine dot,
  // View and the gear the title had no room left and drew as a bare chevron (owner). Just above
  // 500 px the chip's full name and the first and last buttons come back, which left none either.
  it.each([280, 320, 500, 599])(
    'a %ipx panel moves the rules and the moves to a row of their own, so the title keeps room',
    async (width) => {
      await mount(width);
      expect(rowOf(TITLE)).toBe('main');
      expect(rowOf('Settings')).toBe('main');
      expect(rowOf('Previous move')).toBe('moves');
      expect(rowOf('Chinese 7.5')).toBe('moves');
    },
  );

  it('a larger interface scale moves them sooner', async () => {
    useDeviceStore.getState().update({ interfaceScale: 125 });
    await mount(640);
    expect(rowOf('Previous move')).toBe('moves');
  });

  // Trying moves and Modified take about 160 px more: at 680 px the title had under 20 px left.
  it.each([
    [700, false],
    [800, true],
  ])('in a %ipx panel the editing chips share the title row: %s', async (width, shared) => {
    await mount(width, true);
    const status = screen.getByRole('status');
    expect(status).toHaveTextContent('Trying moves');
    expect(status.closest('[data-header-row="main"]') !== null).toBe(shared);
  });

  it('before the panel is measured everything stays on one row', async () => {
    await mount(0);
    expect(rowOf('Previous move')).toBe('main');
  });

  // The engine profile chip (P2 M4) takes about 160 px more on the title row.
  it.each([
    [700, 'moves'],
    [800, 'main'],
  ])(
    'with the engine profile chip, a %ipx panel puts the moves on the %s row',
    async (width, row) => {
      useProfileStore.setState({
        profiles: [
          {
            id: 'own-1',
            name: 'b18 Homebrew',
            current: true,
            source: { kind: 'own', katago: '/k', model: '/m.bin.gz', config: '/c.cfg' },
          },
        ],
        devOverride: false,
      });
      await mount(width);
      expect(screen.getByRole('button', { name: /b18 Homebrew/ })).toBeInTheDocument();
      expect(rowOf(TITLE)).toBe('main');
      expect(rowOf('Previous move')).toBe(row);
    },
  );
});
