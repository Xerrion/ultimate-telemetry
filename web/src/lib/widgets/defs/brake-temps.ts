import type { WidgetDefinition } from '../types';
import Wrapper from './brake-temps.svelte';

export const brakeTempsDefinition: WidgetDefinition<unknown> = {
  id: 'brake-temps',
  displayName: 'Brake Temps',
  description: 'Per-tire brake temperatures.',
  component: Wrapper,
  defaultConfig: {},
  defaultColSpan: 12,
  defaultRowSpan: 5,
  minColSpan: 6,
  minRowSpan: 4,
  supports: (frame) => frame?.wheels !== undefined,
};
