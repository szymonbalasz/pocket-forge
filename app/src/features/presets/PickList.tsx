// The Radix select the preset row and the new-project fields share.
import { Select } from 'radix-ui';

export interface PickListProps {
  id: string;
  testId: string;
  label: string;
  /** The picked option; '' = none is marked, so every option can be picked (again). */
  value: string;
  /** Shown while `value` is ''. */
  text?: string;
  options: readonly { value: string; label: string }[];
  disabled?: boolean;
  onPick(value: string): void;
}

export function PickList(props: PickListProps) {
  return (
    <Select.Root value={props.value} onValueChange={props.onPick} disabled={props.disabled}>
      <Select.Trigger
        className="rgn-select"
        id={props.id}
        aria-label={props.label}
        data-testid={props.testId}
      >
        <span className="pre-select-text">
          <Select.Value placeholder={props.text} />
        </span>
        <Select.Icon className="rgn-select-icon">▾</Select.Icon>
      </Select.Trigger>
      <Select.Portal>
        <Select.Content className="rgn-select-content" position="popper" sideOffset={2}>
          <Select.Viewport>
            {props.options.map((o) => (
              <Select.Item
                key={o.value}
                className="rgn-select-item"
                value={o.value}
                data-testid={`${props.testId}-option`}
                data-record-id={o.value}
              >
                <Select.ItemText>{o.label}</Select.ItemText>
              </Select.Item>
            ))}
          </Select.Viewport>
        </Select.Content>
      </Select.Portal>
    </Select.Root>
  );
}

export const NO_PRESET = { value: 'none', label: 'No preset' };
