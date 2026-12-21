import type { Settings } from "../bindings/Settings";
import type { Backdrop } from "../bindings/Backdrop";

type RGB = [number, number, number];

const hexToRgb = (hex: string): RGB => {
  let h = hex.replace("#", "");
  if (h.length === 3) h = h.split("").map((c) => c + c).join("");
  const n = parseInt(h, 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
};
const rgbToHex = (c: RGB) => "#" + c.map((v) => Math.round(v).toString(16).padStart(2, "0")).join("");

const luminance = ([r, g, b]: RGB) => {
  const f = (c: number) => {
    const v = c / 255;
    return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
};

/* --- OKLab interpolation: perceptually even, no muddy grey midpoint between hues --- */
const toLinear = (c: number) => {
  const v = c / 255;
  return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
};
const toSrgb = (v: number) => 255 * (v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055);
const toOklab = ([r, g, b]: RGB): RGB => {
  const [lr, lg, lb] = [toLinear(r), toLinear(g), toLinear(b)];
  const l = Math.cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb);
  const m = Math.cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb);
  const s = Math.cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb);
  return [0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s];
};
const fromOklab = ([L, A, B]: RGB): RGB => {
  const l = (L + 0.3963377774 * A + 0.2158037573 * B) ** 3;
  const m = (L - 0.1055613458 * A - 0.0638541728 * B) ** 3;
  const s = (L - 0.0894841775 * A - 1.291485548 * B) ** 3;
  const r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
  const g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
  const b = -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s;
  return [r, g, b].map((v) => Math.min(255, Math.max(0, toSrgb(Math.max(0, v))))) as RGB;
};
const mix = (a: RGB, b: RGB, t: number): RGB => {
  const [la, lb] = [toOklab(a), toOklab(b)];
  return fromOklab([la[0] + (lb[0] - la[0]) * t, la[1] + (lb[1] - la[1]) * t, la[2] + (lb[2] - la[2]) * t]);
};
const easeInOut = (t: number) => (t < 0.5 ? 4 * t * t * t : 1 - (-2 * t + 2) ** 3 / 2);

/* --- animated accent: synchronised with the background crossfade --- */
const ACCENT_MS = 1800;
let current: { a: RGB; a2: RGB } | null = null;
let frame = 0;

function setAccentVars(a: RGB, a2: RGB) {
  const root = document.documentElement.style;
  root.setProperty("--accent", rgbToHex(a));
  root.setProperty("--accent-2", rgbToHex(a2));
  root.setProperty("--accent-rgb", a.map(Math.round).join(" "));
  root.setProperty("--accent-contrast", luminance(a) > 0.35 ? "#16110f" : "#ffffff");
}

function reducedMotion(s: Settings) {
  if (s.general.animations === "off") return true;
  if (s.general.animations === "on") return false;
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

function animateAccent(target: { a: RGB; a2: RGB }, instant: boolean) {
  cancelAnimationFrame(frame);
  const from = current;
  if (!from || instant) {
    current = target;
    setAccentVars(target.a, target.a2);
    return;
  }
  const start = performance.now();
  const step = (now: number) => {
    const t = easeInOut(Math.min(1, (now - start) / ACCENT_MS));
    const a = mix(from.a, target.a, t);
    const a2 = mix(from.a2, target.a2, t);
    current = { a, a2 };
    setAccentVars(a, a2);
    if (t < 1) frame = requestAnimationFrame(step);
  };
  frame = requestAnimationFrame(step);
}

/** Applies theme, motion preference and accent colour to :root. */
export function applyTheme(s: Settings | null, backdrop: Backdrop | null) {
  const root = document.documentElement;
  if (!s) return;
  const g = s.general;
  root.dataset.theme = g.theme;
  root.dataset.motion = g.animations === "system" ? "" : g.animations;
  root.style.setProperty("--bg-blur", `${g.backgroundBlur}px`);

  let a = "#e0785f";
  let a2 = "#c2364b";
  switch (g.accent.mode) {
    case "auto":
      a = backdrop?.accent ?? g.accent.color;
      a2 = backdrop?.accentSecondary ?? g.accent.gradientTo;
      break;
    case "manual":
      a = g.accent.color;
      a2 = g.accent.color;
      break;
    case "gradient":
      a = g.accent.gradientFrom;
      a2 = g.accent.gradientTo;
      break;
    case "off":
      a = g.theme === "light" ? "#3a3530" : "#d9d4cb";
      a2 = a;
      break;
  }
  animateAccent({ a: hexToRgb(a), a2: hexToRgb(a2) }, reducedMotion(s));
}
