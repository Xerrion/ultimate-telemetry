import type { WidgetDefinition } from '../types';
import Wrapper from './gforce.svelte';

export const gforceDefinition: WidgetDefinition<unknown> = {
  id: 'gforce',
  displayName: 'G-Force',
  description: 'Lateral/longitudinal acceleration plot with envelope ring.',
  component: Wrapper,
  defaultConfig: {},
  defaultColSpan: 6,
  defaultRowSpan: 4,
  minColSpan: 4,
  minRowSpan: 4,
  supports: (frame) =>
    frame?.motion?.accelX !== undefined ||
    frame?.motion?.accelZ !== undefined,
};
