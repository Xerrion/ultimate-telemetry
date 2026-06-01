import type { Component } from 'svelte';
import type { TelemetryFrame } from '../telemetry';

export interface WidgetProps<TConfig> {
  frame: TelemetryFrame | null;
  config: TConfig;
}

export interface WidgetDefinition<TConfig> {
  /** Stable kebab-case type id, e.g. "speed". Referenced by layout cells. */
  id: string;
  displayName: string;
  description: string;
  component: Component<WidgetProps<TConfig>>;
  defaultConfig: TConfig;
  /** Initial column span when the widget is first added (1..BENTO_GRID_COLUMNS). */
  defaultColSpan: number;
  /** Initial row span when the widget is first added. */
  defaultRowSpan: number;
  /** Minimum allowed column span. Resize gestures clamp to this floor. */
  minColSpan: number;
  /** Minimum allowed row span. Resize gestures clamp to this floor. */
  minRowSpan: number;
  /** Adapter-aware gate. False -> wrapper renders an "unavailable" placeholder. */
  supports: (frame: TelemetryFrame | null) => boolean;
}

/** Storage type for the registry; per-widget config typing happens at the
 * definition edge via WidgetDefinition<TConfig>. */
export type AnyWidgetDefinition = WidgetDefinition<unknown>;

export interface WidgetCell {
  /** Stable per-cell uuid v4; survives widget-type renames within a cell. */
  id: string;
  /** Widget definition id (matches WidgetDefinition.id). */
  type: string;
  /** 1-indexed grid column (1..BENTO_GRID_COLUMNS). */
  col: number;
  /** 1-indexed grid row (1..). The grid auto-grows; there is no hard cap. */
  row: number;
  /** Column span; col + colSpan - 1 must stay within BENTO_GRID_COLUMNS. */
  colSpan: number;
  /** Row span; the grid auto-grows downward to accommodate. */
  rowSpan: number;
  config: unknown;
}

export interface DashboardLayout {
  schemaVersion: 3;
  cells: WidgetCell[];
}
