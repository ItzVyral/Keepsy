import type { Settings } from "../bindings/Settings";
import type { Backdrop } from "../bindings/Backdrop";

const hexToRgb = (hex: string): [number, number, number] => {
  let h = hex.replace("#", "");
  if (h.length === 3) h = h.split("").map((c) => c + c).join("");
  const n = parseInt(h, 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
};

const luminance = ([r, g, b]: number[]) => {
  const f = (c: number) => {
    const v = c / 255;
    return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
};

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
  const rgb = hexToRgb(a);
  root.style.setProperty("--accent", a);
  root.style.setProperty("--accent-2", a2);
  root.style.setProperty("--accent-rgb", rgb.join(" "));
  root.style.setProperty("--accent-contrast", luminance(rgb) > 0.35 ? "#16110f" : "#ffffff");
}
