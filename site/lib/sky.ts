// A sky is a short list of flat colors. The shader never blends them: every cell is
// exactly one of these, and ordered dithering makes the steps between them.

export type Sky = {
  /** Horizon first, zenith last. Up to 8. */
  stops: string[];
  /** Bends height before it picks a stop. Below 1 brings the zenith colors down; above 1 lifts the horizon colors up. */
  gamma: number;
  /** Cloud colors: the shaded side, the body, the lit side. */
  clouds: [string, string, string];
  /** Where the light on the clouds comes from: 1 from above (day), -1 from below (a low sun). */
  lightFrom: 1 | -1;
  /** Clouds gather around `at` (0 is the bottom of the sky, 1 the top) and thin out `spread` away. */
  cloudBand: { at: number; spread: number; cover: number };
  /** A sun disc with a glow. x and y run 0 to 1 from the bottom left. */
  sun?: { x: number; y: number; radius: number; glow: number; color: string };
  /** How many stars show near the top. 0 is none. */
  stars: number;
};

// White text sits on stop 5 and above: #3470d0 is the lightest blue that keeps it at 4.5:1 (4.8:1).
export const DAY: Sky = {
  stops: ["#f6eee3", "#dcebf6", "#b5d5f6", "#8abdf2", "#5f9de9", "#3470d0", "#285fc8", "#1d4db3"],
  gamma: 0.5,
  clouds: ["#8fb4e6", "#d9e8f9", "#ffffff"],
  lightFrom: 1,
  cloudBand: { at: 0.2, spread: 0.32, cover: 0.6 },
  stars: 0,
};

export const DAWN: Sky = {
  stops: ["#f6eee3", "#f9d2a4", "#f4a373", "#dd6c4b", "#a8425a", "#63305f", "#33234f", "#17152e"],
  gamma: 0.62,
  clouds: ["#2a1d3f", "#5a2f5c", "#f08a5c"],
  lightFrom: -1,
  cloudBand: { at: 0.46, spread: 0.3, cover: 0.5 },
  sun: { x: 0.24, y: 0.1, radius: 0.045, glow: 0.2, color: "#fff3df" },
  stars: 1,
};

export function hexToRgb(hex: string): [number, number, number] {
  const value = Number.parseInt(hex.slice(1), 16);
  return [((value >> 16) & 255) / 255, ((value >> 8) & 255) / 255, (value & 255) / 255];
}

/** The same sky as a plain gradient: what shows before the shader's first frame, or without WebGL. */
export function skyGradient(sky: Sky): string {
  const last = sky.stops.length - 1;
  const steps = sky.stops.map((color, index) => {
    // The shader bends height by gamma before it picks a stop; undo that here.
    const height = Math.pow(index / last, 1 / sky.gamma) * 100;
    return `${color} ${height.toFixed(1)}%`;
  });
  return `linear-gradient(to top, ${steps.join(", ")})`;
}
