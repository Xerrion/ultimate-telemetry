// DnD MIME types for the bento editor. Custom subtypes prevent collisions
// with any browser-default text/uri-list payload and let the dashboard's
// dragover handler branch on `dataTransfer.types` (the only payload that
// browsers expose before the drop event fires).
export const WIDGET_CELL_DRAG_TYPE = 'application/x-ultimate-telemetry-cell';
export const WIDGET_TYPE_DRAG_TYPE = 'application/x-ultimate-telemetry-widget-type';
