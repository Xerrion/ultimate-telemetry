import type { WidgetDefinition } from '../types';
import Wrapper from './steering.svelte';

export const steeringDefinition: WidgetDefinition<unknown> = {
  id: 'steering',
  displayName: 'Steering',
  description: 'Steering-wheel indicator with lock-to-lock visualization.',
  component: Wrapper,
  defaultConfig: {},
  defaultColSpan: 6,
  defaultRowSpan: 4,
  minColSpan: 4,
  minRowSpan: 4,
  supports: () => true,
};
