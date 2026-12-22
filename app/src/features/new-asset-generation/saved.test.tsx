// The shared saved-controls cases (shared/spend/savedCases) on the New image tab.
import { act, cleanup, render } from '@testing-library/react';
import { Tooltip } from 'radix-ui';
import { expect } from 'vitest';

import type { FakeTauri } from '../../api/mocks/tauri';
import { generateTab } from '../../shared/generateTabs';
import { savedCases } from '../../shared/spend/savedCases';
import { projectStore } from '../../store/project';
import { regionEditFeature } from '../region-edit';
import { newAssetGenerationFeature } from '.';
import { gen } from './store';
import { mockGenCore, polyfillRadix, PROJECT_DIR } from './testUtils';

const GeneratePanel = regionEditFeature.slots.right!;
let fake: FakeTauri;

savedCases({
  name: 'New image',
  models: ['fake-gen-wh', 'fake-gen-aspect'],
  evaluateCmd: 'gen_controls_evaluate',
  retryCmd: 'gen_job_retry_draft',
  mine: (i) => i.operation === 'generate',
  async open(saved, before) {
    polyfillRadix();
    expect(newAssetGenerationFeature.prefix).toBe('gen'); // registers the tab
    fake = mockGenCore(saved ? { draft: { ...saved, typed_prompt: 'crypt' } } : {});
    before((window as unknown as { __pfMockHandlers: never }).__pfMockHandlers);
    projectStore.reset();
    generateTab.openNextWith('new-image');
    await act(() => projectStore.open(PROJECT_DIR));
    render(
      <Tooltip.Provider>
        <GeneratePanel />
      </Tooltip.Provider>,
    );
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
  retry: () => gen.retry('job'),
  job: (saved) => ({
    ...saved,
    seed: null,
    size: null,
    structure: null,
    references: null,
    typed_prompt: 'crypt',
    prompt_helpers: [],
  }),
  written: (i) => {
    const { model_id, controls } = (i.draft as { generate: Record<string, unknown> }).generate;
    return { model_id, controls };
  },
});
