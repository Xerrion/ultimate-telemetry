import type { WidgetDefinition } from '../types';
import Wrapper from './gear.svelte';

export const gearDefinition: WidgetDefinition<unknown> = {
  id: 'gear',
  displayName: 'Gear',
  description: 'Current gear with crossfade on shift.',
  component: Wrapper,
  defaultConfig: {},
  defaultColSpan: 4,
  defaultRowSpan: 4,
  minColSpan: 3,
  minRowSpan: 3,
  supports: () => true,
};
