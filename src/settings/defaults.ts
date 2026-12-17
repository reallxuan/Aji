import type { UiSettings } from '../transport/generated/UiSettings';

/** What the controls show before the stored settings arrive; they stay disabled until then. */
export const DEFAULTS: UiSettings = {
  language: 'system',
  theme: 'system',
  discLines: ['winrate', 'scoreLead'],
  visitLimit: null,
  defaultRules: { kind: 'chinese' },
  showCoordinates: true,
  perspective: 'black',
  showNextMove: true,
  analyseOnOpen: false,
  cacheCapMb: 1024,
  boardSync: false,
  foxKeepBehind: false,
  saveAnalysis: false,
  jobOptions: {
    scope: 'line',
    range: { kind: 'whole' },
    side: 'both',
    visits: 500,
    boost: { on: true, threshold: 10, visits: 3000 },
  },
};

/** Settings for tests: the defaults with `over` applied. */
export function makeSettings(over: Partial<UiSettings> = {}): UiSettings {
  return { ...DEFAULTS, ...over };
}
