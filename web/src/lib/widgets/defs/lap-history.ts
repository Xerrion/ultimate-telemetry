import type { WidgetDefinition } from '../types';
import Wrapper from './lap-history.svelte';

export const lapHistoryDefinition: WidgetDefinition<unknown> = {
  id: 'lap-history',
  displayName: 'Lap History',
  description: 'Current / last / best lap times with projected delta.',
  component: Wrapper,
  defaultConfig: {},
  defaultColSpan: 8,
  defaultRowSpan: 4,
  minColSpan: 6,
  minRowSpan: 3,
  supports: (frame) => frame?.session !== undefined,
};
