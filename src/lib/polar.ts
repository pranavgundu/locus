/**
 * Polar area, slope and arc length are not engine functions. Typing their
 * names (or pressing their keypad keys) inserts the formula itself, built from
 * `∫` and `d/dθ`, with blanks for the radius, bounds and angle. The engine only
 * has to know integrals and derivatives.
 *
 * In degrees mode θ is measured in degrees, so the formulas carry the π/180
 * conversion visibly: area ½·(π/180)∫r² dθ and arc length
 * ∫√((π/180)²r² + (dr/dθ)²) dθ. The slope is a ratio of two θ-derivatives, so
 * the unit cancels and one formula serves both modes.
 */
export const POLAR_TEMPLATES = ["polararea", "polarslope", "polararclength"] as const;
export type PolarTemplate = (typeof POLAR_TEMPLATES)[number];

const BLANK = String.raw`\left(\right)`;
const DEGREES = String.raw`\frac{\pi}{180}`;
const dTheta = (body: string) => String.raw`\frac{d}{d\theta}\left(${body}\right)`;

export function polarTemplate(name: PolarTemplate, angleMode: "radians" | "degrees"): string {
  const degrees = angleMode === "degrees";
  switch (name) {
    case "polararea":
      return String.raw`\frac{1}{2}${degrees ? String.raw`\cdot${DEGREES}` : ""}\int_{}^{}${BLANK}^{2}d\theta`;
    case "polararclength": {
      const radius = degrees ? String.raw`\left(${DEGREES}\right)^{2}${BLANK}^{2}` : `${BLANK}^{2}`;
      return String.raw`\int_{}^{}\sqrt{${radius}+\left(${dTheta(BLANK)}\right)^{2}}d\theta`;
    }
    case "polarslope":
      return String.raw`\frac{${dTheta(String.raw`${BLANK}\sin\theta`)}}{${dTheta(String.raw`${BLANK}\cos\theta`)}}\operatorname{with}\theta=${BLANK}`;
  }
}

/** The template a run of typed letters has just completed, if any. */
export const completedTemplate = (letters: string) => POLAR_TEMPLATES.find((name) => letters.endsWith(name));
