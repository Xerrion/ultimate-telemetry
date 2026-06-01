import type { AnyWidgetDefinition } from './types';
import { shiftDefinition } from './defs/shift';
import { speedDefinition } from './defs/speed';
import { gearDefinition } from './defs/gear';
import { rpmDefinition } from './defs/rpm';
import { lapHistoryDefinition } from './defs/lap-history';
import { fuelDefinition } from './defs/fuel';
import { steeringDefinition } from './defs/steering';
import { gforceDefinition } from './defs/gforce';
import { pedalTraceDefinition } from './defs/pedal-trace';
import { trackMapDefinition } from './defs/track-map';
import { surfaceTempsDefinition } from './defs/surface-temps';
import { brakeTempsDefinition } from './defs/brake-temps';

// Static manifest: deterministic palette ordering = array order. Adding a
// widget is a one-line append here plus a one-file `defs/<id>.ts`.
export const WIDGETS: readonly AnyWidgetDefinition[] = [
  shiftDefinition,
  speedDefinition,
  gearDefinition,
  rpmDefinition,
  lapHistoryDefinition,
  fuelDefinition,
  steeringDefinition,
  gforceDefinition,
  pedalTraceDefinition,
  trackMapDefinition,
  surfaceTempsDefinition,
  brakeTempsDefinition,
] as const;

export const WIDGETS_BY_ID: ReadonlyMap<string, AnyWidgetDefinition> = new Map(
  WIDGETS.map((w) => [w.id, w])
);

export function getWidget(id: string): AnyWidgetDefinition | undefined {
  return WIDGETS_BY_ID.get(id);
}
