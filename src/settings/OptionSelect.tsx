import { createContext, useContext } from 'react';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';

/**
 * Whether a choice of three or more options shows as a select rather than side by side: in a
 * settings column too narrow for them (under 360 px at 100 %, the classic layout's 280 px right
 * column). Two options always fit.
 */
export const OptionsAsSelect = createContext(false);

/** True when `options` should show as a select here. */
export function useOptionsAsSelect(options: readonly unknown[]): boolean {
  return useContext(OptionsAsSelect) && options.length > 2;
}

/** One of a few options, as a select: what a segmented control becomes in a narrow column. */
export function OptionSelect<T extends string>({
  label,
  value,
  options,
  disabled = false,
  onChange,
}: {
  label: string;
  value: T;
  options: Array<[T, string]>;
  disabled?: boolean;
  onChange(value: T): void;
}) {
  return (
    <Select
      value={value}
      disabled={disabled}
      onValueChange={(next) => next !== value && onChange(next as T)}
    >
      <SelectTrigger size="sm" className="max-w-full min-w-32" aria-label={label}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {options.map(([option, text]) => (
          <SelectItem key={option} value={option}>
            {text}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
