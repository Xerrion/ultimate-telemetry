import type { WidgetDefinition } from '../types';
import Wrapper from './surface-temps.svelte';

export const surfaceTempsDefinition: WidgetDefinition<unknown> = {
  id: 'surface-temps',
  displayName: 'Surface Temps',
  description: 'Per-tire surface temperatures with pressure overlay.',
  component: Wrapper,
  defaultConfig: {},
  defaultColSpan: 12,
  defaultRowSpan: 5,
  minColSpan: 6,
  minRowSpan: 4,
  supports: (frame) => frame?.wheels !== undefined,
};
