import { render, screen, within } from '@testing-library/react';
import { I18nextProvider } from 'react-i18next';
import { afterEach, expect, it } from 'vitest';
import { createI18n } from '../i18n/createI18n';
import { resetLiveStore, useLiveStore } from '../live/liveStore';
import type { LiveGame } from '../transport/generated/LiveGame';
import { TabRow } from './TabRow';

afterEach(resetLiveStore);

const row: LiveGame = {
  id: 'room-1',
  event: 'Spring Cup',
  black: 'Lee Sedol',
  white: 'Park Junghwan',
  date: '2026-12-05',
  startTime: '19:00',
  moves: 12,
  status: 'live',
  result: null,
  relayedBy: null,
  link: 'https://home.yikeweiqi.com/#/live/room-1',
};

const show = () =>
  render(
    <I18nextProvider i18n={createI18n('en')}>
      <TabRow panels={panels} active={0} onSelect={() => {}} />
    </I18nextProvider>,
  );

const panels = [{ kind: 'tree' as const }, { kind: 'live' as const }];

it('marks the live tab while a game is live', () => {
  useLiveStore.setState({ firstPage: [row] });
  show();
  const tab = screen.getByRole('tab', { name: /Live/ });
  expect(within(tab).getByRole('img', { name: 'Games are live' })).toBeTruthy();
  expect(within(screen.getAllByRole('tab')[0]).queryByRole('img')).toBeNull();
});

it('has no mark without a live game', () => {
  useLiveStore.setState({ firstPage: [{ ...row, status: 'upcoming' }] });
  show();
  expect(screen.queryByRole('img')).toBeNull();
});
