import { usePlatformFiles } from '../platform/PlatformProvider';
import { usePanelWidth } from '../layout/usePanelWidth';
import { PHONE_STATUS_HEIGHT } from '../layout/constants';
import { useDeviceStore } from '../device/deviceStore';
import { useGameStore } from '../game/gameStore';
import { SettingsIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { usePanelStore } from '../app/panelStore';
import { cn } from 'cn';
import { ProfileChip } from '../engine/ProfileChip';
import { useProfileStore } from '../engine/profileStore';
import { EngineIndicator } from './EngineIndicator';
import { GameMenu } from './GameMenu';
import { MoveCounter } from './MoveCounter';
import { NavButtons } from './NavButtons';
import { RulesChip } from './RulesChip';
import { ViewMenu } from './ViewMenu';
import { useOs } from '../app/useOs';

const openSettings = () => usePanelStore.getState().show('settings');

/**
 * Below this panel width, at 100 % interface scale, the rules chip and the move buttons take a row
 * of their own under the title. On one row, the chip, the buttons with a three-digit counter, the
 * engine dot, 视图 and the gear take about 490 px, so a narrower panel (the classic layout's right
 * column is 280 px) left the title no room at all (owner, 2026-11-25).
 */
const MOVES_ROW_WIDTH = 600;
/** The engine profile chip (P2 M4) takes about this much more of the title row, gap included. */
const CHIP_ROOM = 160;
/**
 * Below this panel width, likewise scaled, 试下 and 已修改 take a row of their own: the two chips
 * take about 160 px, which at 680 px left the title under 20 px (owner, 2026-11-25).
 */
const STATUS_ROW_WIDTH = 760;

/**
 * The analysis panel's header (design 5.7): the game title and its menu, the rules chip, move
 * navigation, the engine dot and the gear. While it shows, the board's keys work. In a narrow
 * panel (under 500 px) the chip shows only the komi and the first and last buttons step aside,
 * so the title keeps room; Home, End and the counter still reach both ends. Narrower still, the
 * chip and the moves go to a second row.
 */
export function PanelHeader({
  compact = false,
  touch = false,
  narrow = false,
}: {
  /** The phone header (P2 M1 design 5.5): title, move counter, engine dot and gear. */
  compact?: boolean;
  /** Touch targets of at least 44 px. */
  touch?: boolean;
  narrow?: boolean;
} = {}) {
  const { t } = useTranslation();
  const tryout = useGameStore((s) => s.snapshot?.tryout != null);
  const changed = useGameStore((s) => !!s.snapshot?.changed);
  const panelWidth = usePanelWidth();
  // The chips and the buttons are sized in rem, so a larger interface scale needs a wider panel.
  const scale = useDeviceStore((s) => s.settings.interfaceScale);
  const below = (width: number) => panelWidth > 0 && panelWidth < (width * scale) / 100;
  const separateStatus = compact || below(STATUS_ROW_WIDTH);
  // The chip shows whenever a profile or the development engine runs (ProfileChip).
  const chip = useProfileStore((s) => s.devOverride || s.profiles.some((p) => p.current));
  const movesRow = !compact && below(MOVES_ROW_WIDTH + (chip ? CHIP_ROOM : 0));
  const inset = cn(
    compact ? 'px-3' : 'pr-[18px] pl-6',
    !narrow && !compact && 'pl-[30px] pointer-coarse:pl-[50px]',
  );
  const os = useOs();
  const { browserMenus } = usePlatformFiles();
  const status = (tryout || changed) && (
    <div
      role="status"
      className={cn('flex shrink-0 items-center gap-1.5', separateStatus && 'px-3')}
      style={separateStatus ? { height: PHONE_STATUS_HEIGHT } : undefined}
    >
      {tryout && (
        <span className="flex-none whitespace-nowrap rounded-full border border-amber-600/50 px-1.5 text-[11px] text-amber-700 dark:text-amber-400">
          {t('edit.trying')}
        </span>
      )}
      {changed && (
        <span className="flex-none whitespace-nowrap rounded-full border border-hairline px-1.5 text-[11px] text-text-muted">
          {t('title.changed')}
        </span>
      )}
    </div>
  );
  return (
    <header className="@container flex-none border-b border-hairline">
      <div
        data-header-row="main"
        className={cn(
          'flex items-center gap-2.5 @max-[500px]:gap-1.5',
          compact ? 'h-[51px]' : 'h-[55px]',
          inset,
        )}
      >
        <div className="flex min-w-0 flex-1 items-center">
          <GameMenu touch={touch || compact} narrow={narrow} />
        </div>
        {!separateStatus && status}
        {compact ? (
          <MoveCounter />
        ) : (
          !movesRow && (
            <>
              <RulesChip narrow={narrow} />
              <NavButtons touch={touch} />
            </>
          )
        )}
        {/* The phone has no room: its profiles are in Settings (P2 M4 design 6.2). */}
        {!compact && <ProfileChip />}
        <EngineIndicator touch={touch} />
        {/* On the Mac, 布局 and 截图 are in the menu bar's 显示 and 文件 menus. */}
        {(compact || browserMenus || (os !== null && os !== 'macos')) && <ViewMenu touch={touch} />}
        <button
          type="button"
          className={cn(
            'flex flex-none items-center justify-center rounded-sm text-text-muted hover:text-text',
            touch ? 'min-h-11 min-w-11' : 'size-7',
          )}
          aria-label={t('panel.settings')}
          onClick={openSettings}
        >
          <SettingsIcon className="size-4" aria-hidden />
        </button>
      </div>
      {movesRow && (
        <div
          data-header-row="moves"
          // At a large interface scale the two may not fit side by side: the buttons wrap under
          // the chip, still at the right.
          className={cn('-mt-2 flex flex-wrap items-center gap-x-1.5 gap-y-1 pb-2.5', inset)}
        >
          <RulesChip narrow={narrow} />
          <div className="ml-auto">
            <NavButtons touch={touch} />
          </div>
        </div>
      )}
      {separateStatus && status}
    </header>
  );
}
