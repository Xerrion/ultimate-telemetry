import '@testing-library/jest-dom/vitest';

// jsdom doesn't implement matchMedia; Svelte 5's reactive `window` primitives
// (used transitively by @threlte/core) call it at module init, so any test
// that loads a Threlte component fails at import time without this shim.
if (typeof window !== 'undefined' && typeof window.matchMedia !== 'function') {
  window.matchMedia = (query: string): MediaQueryList => ({
    matches: false,
    media: query,
    onchange: null,
    addListener: () => {},
    removeListener: () => {},
    addEventListener: () => {},
    removeEventListener: () => {},
    dispatchEvent: () => false
  });
}

// jsdom also lacks ResizeObserver, which @threlte/core's useMeasure relies on
// to size the WebGL canvas. A no-op stub is enough for component-mount tests.
if (typeof globalThis.ResizeObserver === 'undefined') {
  globalThis.ResizeObserver = class {
    observe(): void {}
    unobserve(): void {}
    disconnect(): void {}
  };
}

// jsdom has no WebGL implementation; Three.js's WebGLRenderer throws at
// construction if `canvas.getContext('webgl2'|'webgl')` returns null. We
// install a Proxy that satisfies every property access with a no-op so the
// renderer can be instantiated under test without rendering anything real.
const originalGetContext = HTMLCanvasElement.prototype.getContext;
const webglStub: unknown = new Proxy(
  {
    canvas: null as unknown,
    drawingBufferWidth: 1,
    drawingBufferHeight: 1,
    getContextAttributes: () => ({}),
    getExtension: () => null,
    getParameter: () => 'WebGL 2.0 (stub)',
    getShaderPrecisionFormat: () => ({ rangeMin: 1, rangeMax: 1, precision: 1 }),
    createBuffer: () => ({}),
    createTexture: () => ({}),
    createProgram: () => ({}),
    createShader: () => ({}),
    createFramebuffer: () => ({}),
    createRenderbuffer: () => ({}),
    createVertexArray: () => ({})
  },
  {
    get(target: Record<string, unknown>, prop: string): unknown {
      if (prop in target) return target[prop];
      return () => undefined;
    }
  }
);
HTMLCanvasElement.prototype.getContext = function patchedGetContext(
  this: HTMLCanvasElement,
  contextId: string,
  ...rest: unknown[]
): unknown {
  if (contextId === 'webgl2' || contextId === 'webgl' || contextId === 'experimental-webgl') {
    return webglStub;
  }
  return (originalGetContext as (...args: unknown[]) => unknown).call(this, contextId, ...rest);
} as typeof HTMLCanvasElement.prototype.getContext;
