import type { WidgetDefinition } from '../types';
import Wrapper from './pedal-trace.svelte';

export const pedalTraceDefinition: WidgetDefinition<unknown> = {
  id: 'pedal-trace',
  displayName: 'Pedal Trace',
  description: 'Rolling 6s history of throttle, brake, and clutch input.',
  component: Wrapper,
  defaultConfig: {},
  defaultColSpan: 24,
  defaultRowSpan: 4,
  minColSpan: 8,
  minRowSpan: 3,
  supports: () => true,
};
