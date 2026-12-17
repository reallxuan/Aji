import { act, fireEvent, screen, within } from '@testing-library/react';
import { afterEach, expect, it } from 'vitest';
import { resetGameStore } from '../game/gameStore';
import { renderWithGame } from '../game/renderWithGame';
import { GameMenu } from '../panel/GameMenu';
import { makeSettings } from '../settings/defaults';
import { useSettingsStore } from '../settings/settingsStore';
import type { Request } from '../transport/generated/Request';
import type { SyncWindow } from '../transport/generated/SyncWindow';
import { SyncFoxDialog } from './SyncFoxDialog';
import { useSyncFoxStore } from './syncFox';

afterEach(() => {
  resetGameStore();
  useSettingsStore.setState({ settings: null });
  useSyncFoxStore.setState({ windows: null });
});

const win = (id: string, title: string): SyncWindow => ({ id, title, minimised: false });

async function syncFrom(windows: SyncWindow[]) {
  useSettingsStore.setState({ settings: makeSettings({ boardSync: true }) });
  const harness = renderWithGame(
    <>
      <GameMenu />
      <SyncFoxDialog />
    </>,
    {
      answer: (request) => {
        if (request.type === 'appInfo')
          return {
            type: 'appInfo',
            version: '0.1.0',
            os: 'windows',
            arch: 'x86_64',
            boardSync: true,
          };
        if (request.type === 'syncWindows') return { type: 'syncWindows', windows };
        return undefined;
      },
    },
  );
  await act(async () => {});
  const trigger = screen.getByRole('button', { name: '未命名棋局' });
  await act(async () => void fireEvent.keyDown(trigger, { key: 'Enter' }));
  const item = within(screen.getByRole('menu')).getByRole('menuitem', { name: /同步野狐/ });
  await act(async () => void fireEvent.click(item));
  return harness;
}

const starts = (requests: Request[]) => requests.filter((r) => r.type === 'syncStart');

it('one Fox window starts at once, with the note for the root', async () => {
  const { requests } = await syncFrom([win('7', '> 45851号对弈房 观战中[第89手]')]);
  expect(starts(requests)).toEqual([
    { type: 'syncStart', window: '7', expectedRevision: 1, note: '野狐同步' },
  ]);
  expect(screen.queryByRole('dialog')).toBeNull();
});

it('several windows list their titles, and the chosen one starts', async () => {
  const { requests } = await syncFrom([
    win('7', '> 45851号对弈房 观战中[第89手]'),
    win('8', '> 23|890号房间 对弈中[第03手]'),
  ]);
  const dialog = screen.getByRole('dialog', { name: '同步哪个野狐窗口？' });
  expect(within(dialog).getByText(/45851号对弈房/)).toBeInTheDocument();
  await act(async () => void fireEvent.click(within(dialog).getByText(/23\|890号房间/)));
  await act(async () => void fireEvent.click(within(dialog).getByRole('button', { name: '同步' })));
  expect(starts(requests)).toEqual([
    { type: 'syncStart', window: '8', expectedRevision: 1, note: '野狐同步' },
  ]);
});

it('no window says what to open', async () => {
  const { requests } = await syncFrom([]);
  const dialog = screen.getByRole('dialog', { name: '没有可同步的野狐对局' });
  expect(dialog).toHaveTextContent('请先在野狐中打开一盘对局');
  expect(starts(requests)).toEqual([]);
});
