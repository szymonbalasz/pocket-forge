// The shared spend cases (shared/spend/spendCases) on the New image tab.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { Tooltip } from 'radix-ui';
import { expect } from 'vitest';

import type { FakeTauri } from '../../api/mocks/tauri';
import { generateTab } from '../../shared/generateTabs';
import { spendCases } from '../../shared/spend/spendCases';
import { projectStore } from '../../store/project';
import { regionEditFeature } from '../region-edit';
import { newAssetGenerationFeature } from '.';
import { gen } from './store';
import { mockGenCore, polyfillRadix, PROJECT_DIR } from './testUtils';

const GeneratePanel = regionEditFeature.slots.right!;
/** The mocked core's spend (RGN's: both flows share it). */
const rgnState = () =>
  (window as unknown as { __pfRgnMock: { state(): object } }).__pfRgnMock.state();
let fake: FakeTauri;

spendCases({
  name: 'New image',
  estimateCmd: 'gen_job_estimate',
  submitCmd: 'gen_job_submit',
  submitId: 'gen-panel-submit',
  reasonId: 'gen-panel-submit-reason',
  retryId: 'gen-panel-estimate-retry',
  async open({ spend, unknownCost }) {
    polyfillRadix();
    expect(newAssetGenerationFeature.prefix).toBe('gen'); // registers the tab
    fake = mockGenCore({ gen: { costPerImage: unknownCost ? 'unknown' : 1 } });
    Object.assign(rgnState(), spend);
    projectStore.reset();
    generateTab.openNextWith('new-image');
    await act(() => projectStore.open(PROJECT_DIR));
    render(
      <Tooltip.Provider>
        <GeneratePanel />
      </Tooltip.Provider>,
    );
    await waitFor(() => expect(gen.get().fit).not.toBeNull());
    fireEvent.change(screen.getByTestId('prm-block-prompt'), { target: { value: 'crypt' } });
    return fake;
  },
  close() {
    act(() => projectStore.reset()); // while mounted, so both stores let the project go
    cleanup();
    fake.uninstall();
    generateTab.select('region');
  },
  state: () => gen.get(),
  setCount: (n) => gen.setValue('num_samples', n),
  confirm: (plan) => gen.confirm(plan),
});
