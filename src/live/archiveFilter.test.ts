import { expect, it } from 'vitest';
import type { LiveHistoryGame } from '../transport/generated/LiveHistoryGame';
import {
  OPEN_FILTER,
  archiveYears,
  filterArchive,
  gameYear,
  isFiltering,
  type ArchiveFilter,
} from './archiveFilter';

const game = (id: string, over: Partial<LiveHistoryGame> = {}): LiveHistoryGame => ({
  id,
  event: 'Historical Cup',
  date: '2010-05-01',
  black: 'Ke Jie',
  white: 'Hu Ranmin',
  blackRank: '9p',
  whiteRank: '5p',
  komi: 7.5,
  result: 'B+R',
  ...over,
});

const ids = (games: LiveHistoryGame[]) => games.map((g) => g.id);
const filter = (over: Partial<ArchiveFilter>): ArchiveFilter => ({ ...OPEN_FILTER, ...over });

it('matches text against the event and both players, ignoring case and spaces', () => {
  const games = [
    game('a', { event: 'Spring Cup' }),
    game('b', { white: 'Park Junghwan' }),
    game('c', { black: 'Shin Jinseo' }),
  ];
  expect(ids(filterArchive(games, filter({ text: 'spring' })))).toEqual(['a']);
  expect(ids(filterArchive(games, filter({ text: ' PARK ' })))).toEqual(['b']);
  expect(ids(filterArchive(games, filter({ text: 'shin' })))).toEqual(['c']);
  expect(filterArchive(games, filter({ text: 'nobody' }))).toEqual([]);
  expect(ids(filterArchive(games, filter({ text: '' })))).toEqual(['a', 'b', 'c']);
});

it('keeps both ends of a year range, in either order', () => {
  const games = ['2009', '2010', '2011', '2012', '2013'].map((y) =>
    game(y, { date: `${y}-01-01` }),
  );
  const forward = ids(filterArchive(games, filter({ from: 2010, to: 2012 })));
  expect(forward.sort()).toEqual(['2010', '2011', '2012']);
  const backward = ids(filterArchive(games, filter({ from: 2012, to: 2010 })));
  expect(backward.sort()).toEqual(['2010', '2011', '2012']);
  expect(ids(filterArchive(games, filter({ from: 2012 }))).sort()).toEqual(['2012', '2013']);
  expect(ids(filterArchive(games, filter({ to: 2010 }))).sort()).toEqual(['2009', '2010']);
});

it('keeps undated games with open ends and drops them once an end is set', () => {
  const games = [game('blank', { date: '' }), game('odd', { date: 'unknown' }), game('dated')];
  expect(ids(filterArchive(games, OPEN_FILTER))).toEqual(['dated', 'blank', 'odd']);
  expect(ids(filterArchive(games, filter({ from: 2000 })))).toEqual(['dated']);
  expect(ids(filterArchive(games, filter({ to: 2030 })))).toEqual(['dated']);
});

it('orders by date both ways, keeping ties in source order and undated games last', () => {
  const games = [
    game('mid1', { date: '2011-03-03' }),
    game('none', { date: '' }),
    game('old', { date: '2009-01-01' }),
    game('mid2', { date: '2011-03-03' }),
    game('new', { date: '2015-12-31' }),
  ];
  expect(ids(filterArchive(games, filter({ order: 'newest' })))).toEqual([
    'new',
    'mid1',
    'mid2',
    'old',
    'none',
  ]);
  expect(ids(filterArchive(games, filter({ order: 'oldest' })))).toEqual([
    'old',
    'mid1',
    'mid2',
    'new',
    'none',
  ]);
});

it('reads the year from the first four digits of the date', () => {
  expect(gameYear(game('a', { date: '2008-12-16' }))).toBe(2008);
  expect(gameYear(game('b', { date: '' }))).toBeNull();
  expect(gameYear(game('c', { date: '08-12-16' }))).toBeNull();
});

it('lists the distinct years, newest first', () => {
  const games = [
    game('a', { date: '2010-01-01' }),
    game('b', { date: '2012-01-01' }),
    game('c', { date: '2010-06-01' }),
    game('d', { date: '' }),
  ];
  expect(archiveYears(games)).toEqual([2012, 2010]);
});

it('says whether a filter narrows the list', () => {
  expect(isFiltering(OPEN_FILTER)).toBe(false);
  expect(isFiltering(filter({ text: '  ' }))).toBe(false);
  expect(isFiltering(filter({ order: 'oldest' }))).toBe(false);
  expect(isFiltering(filter({ text: 'Ke' }))).toBe(true);
  expect(isFiltering(filter({ from: 2010 }))).toBe(true);
  expect(isFiltering(filter({ to: 2010 }))).toBe(true);
});
