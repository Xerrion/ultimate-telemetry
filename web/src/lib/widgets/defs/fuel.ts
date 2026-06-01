import type { WidgetDefinition } from '../types';
import Wrapper from './fuel.svelte';

export const fuelDefinition: WidgetDefinition<unknown> = {
  id: 'fuel',
  displayName: 'Fuel',
  description: 'Fuel remaining with projected laps based on last-lap burn rate.',
  component: Wrapper,
  defaultConfig: {},
  defaultColSpan: 8,
  defaultRowSpan: 4,
  minColSpan: 4,
  minRowSpan: 3,
  supports: (frame) => frame?.fuel !== undefined,
};
