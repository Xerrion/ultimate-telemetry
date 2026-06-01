import type { WidgetDefinition } from '../types';
import Wrapper from './speed.svelte';

export const speedDefinition: WidgetDefinition<unknown> = {
  id: 'speed',
  displayName: 'Speed',
  description: 'Radial gauge for vehicle ground speed (km/h).',
  component: Wrapper,
  defaultConfig: {},
  defaultColSpan: 6,
  defaultRowSpan: 4,
  minColSpan: 4,
  minRowSpan: 3,
  supports: () => true,
};
