// FR-MCP-29, FR-RGN-53, FR-PRJ-65 (D2 = A+): an agent job's request as sent, read-only: the
// "Final prompt (as sent)", the model and the sent controls, from the iteration row's `request`.
// Shown in the tracker chip's tooltip (RGN) and on an opened Results iteration (PRJ). Nothing of
// it reaches the panel or the draft; Retry takes it over (FR-RGN-21).

/** The row's `request` (api `AgentRequest`; shared code doesn't import api). */
export interface SentRequest {
  final_prompt: string;
  model_id: string;
  controls: Record<string, unknown>;
}

/** A sent control value as text (`null` and objects included). */
export function controlText(v: unknown): string {
  if (v === null || v === undefined) return '—';
  if (typeof v === 'string') return v;
  if (typeof v === 'number' || typeof v === 'boolean') return String(v);
  return JSON.stringify(v);
}

export function AgentRequestBlock({ request, testId }: { request: SentRequest; testId: string }) {
  const controls = Object.entries(request.controls ?? {});
  return (
    <div className="pf-agent-request small" data-testid={testId}>
      <div className="muted">Final prompt (as sent)</div>
      <p className="pf-agent-request-prompt" data-testid={`${testId}-text`}>
        {request.final_prompt}
      </p>
      <div>
        <span className="muted">Model </span>
        <span data-testid={`${testId}-model`}>{request.model_id}</span>
      </div>
      {controls.length > 0 && (
        <dl className="pf-agent-request-controls tabular" data-testid={`${testId}-controls`}>
          {controls.map(([k, v]) => (
            <div key={k} data-record-id={k}>
              <dt className="muted">{k}</dt>
              <dd>{controlText(v)}</dd>
            </div>
          ))}
        </dl>
      )}
    </div>
  );
}
