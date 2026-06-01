import type { WidgetDefinition } from '../types';
import Wrapper from './shift.svelte';

export const shiftDefinition: WidgetDefinition<unknown> = {
  id: 'shift',
  displayName: 'Shift Optimizer',
  description: 'Rev-bar with optimal-shift hint, ambient urgency tint source.',
  component: Wrapper,
  defaultConfig: {},
  defaultColSpan: 24,
  defaultRowSpan: 1,
  minColSpan: 8,
  minRowSpan: 1,
  supports: () => true,
};
