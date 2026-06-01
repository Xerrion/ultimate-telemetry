import type { WidgetDefinition } from '../types';
import Wrapper from './rpm.svelte';

export const rpmDefinition: WidgetDefinition<unknown> = {
  id: 'rpm',
  displayName: 'RPM',
  description: 'Radial gauge with redline marker at 90% of max RPM.',
  component: Wrapper,
  defaultConfig: {},
  defaultColSpan: 6,
  defaultRowSpan: 4,
  minColSpan: 4,
  minRowSpan: 3,
  supports: () => true,
};
