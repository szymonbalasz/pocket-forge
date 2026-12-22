// The shared spend cases (shared/spend/spendCases) on the Region edit tab.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { Tooltip } from 'radix-ui';
import { expect } from 'vitest';

import type { FakeTauri } from '../../api/mocks/tauri';
import { spendCases } from '../../shared/spend/spendCases';
import { projectStore } from '../../store/project';
import { GeneratePanel } from './GeneratePanel';
import { rgn } from './store';
import { mockCore, polyfillRadix } from './testUtils';

let fake: FakeTauri;

spendCases({
  name: 'Region edit',
  estimateCmd: 'rgn_job_estimate',
  submitCmd: 'rgn_job_submit',
  submitId: 'rgn-panel-submit',
  reasonId: 'rgn-panel-submit-reason',
  retryId: 'rgn-panel-estimate-retry',
  async open({ spend, unknownCost }) {
    polyfillRadix();
    rgn.detach();
    fake = mockCore({ spend, costPerSample: unknownCost ? 'unknown' : 1 });
    projectStore.reset();
    await act(() => projectStore.open('C:/pf-test/library/Maps/map'));
    render(
      <Tooltip.Provider>
        <GeneratePanel />
      </Tooltip.Provider>,
    );
    await waitFor(() => expect(rgn.get().evaluation).not.toBeNull());
    act(() => rgn.setRegion({ x: 400, y: 400, w: 512, h: 512 }));
    await waitFor(() => expect(rgn.get().fit).not.toBeNull());
    fireEvent.change(screen.getByTestId('prm-block-prompt'), { target: { value: 'kitchen' } });
    return fake;
  },
  close() {
    cleanup();
    rgn.detach();
    fake.uninstall();
  },
  state: () => rgn.get(),
  setCount: (n) => rgn.setValue('num_samples', n),
  confirm: (plan) => rgn.confirm(plan),
});
