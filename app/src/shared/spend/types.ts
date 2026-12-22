// What the spend flow reads from the core's answers. `shared/` imports no other layer (AGENTS §9),
// so these name only the fields the flow uses; the api's own types satisfy them.

/** One control of a model's capabilities (provider spec Appendix C). */
export interface Control {
  name: string;
  type: 'int' | 'float' | 'enum' | 'bool' | 'string' | 'seed' | 'image' | 'mask';
  role: string;
  min: number | null;
  max: number | null;
  step: number | null;
  allowed: unknown[];
  default: unknown;
  required: boolean;
  cost_affecting: boolean;
}

export interface ModelControls {
  controls: Control[];
  prompt_required: boolean;
}

/** One control after the model's rules ran (FR-RGN-33). */
export interface EvaluatedControl {
  name: string;
  visible: boolean;
  required: boolean;
  value: unknown;
  reset: boolean;
}

export interface Evaluation {
  controls: EvaluatedControl[];
  /** Given names this model has no control for. */
  unknown: string[];
}

export type SpendNeed = 'threshold' | 'unknown_cost' | 'set_cap';

/** The session's spend and its limits (FR-RGN-14–16). */
export interface SpendLimits {
  spend: number;
  cap: number | null;
  threshold: number | null;
}

/** What the confirm needs from an estimate: RGN's, or GEN's (no region fit, FR-GEN-21). */
export interface SpendEstimate extends SpendLimits {
  estimate_id: string;
  cost: { amount: number | 'unknown'; unit: string };
  needs: SpendNeed[];
  over_cap: boolean;
  references: number;
  reference_notices: { code: string; key?: string }[];
}
