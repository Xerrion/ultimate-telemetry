import type { WidgetDefinition } from '../types';
import Wrapper from './track-map.svelte';

export const trackMapDefinition: WidgetDefinition<unknown> = {
  id: 'track-map',
  displayName: 'Track Map',
  description: 'Top-down racing line with per-segment color by worst-corner slip.',
  component: Wrapper,
  defaultConfig: {},
  defaultColSpan: 8,
  defaultRowSpan: 8,
  minColSpan: 6,
  minRowSpan: 6,
  supports: (frame) => frame?.position !== undefined,
};
