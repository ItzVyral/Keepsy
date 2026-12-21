export const img = (path: string | null | undefined, size: "w92" | "w185" | "w342" | "w500" | "w780" | "original" = "w342") =>
  path ? `https://image.tmdb.org/t/p/${size}${path}` : null;

export function bytes(n: number | null | undefined, digits = 1): string {
  if (!n || n <= 0) return "0 o";
  const units = ["o", "Ko", "Mo", "Go", "To", "Po"];
  const i = Math.min(units.length - 1, Math.floor(Math.log(n) / Math.log(1024)));
  return `${(n / 1024 ** i).toLocaleString("fr-FR", { maximumFractionDigits: i >= 3 ? digits : 0 })} ${units[i]}`;
}

export const speed = (n: number) => (n > 0 ? `${bytes(n)}/s` : "—");

export function duration(sec: number | null | undefined): string {
  if (sec == null || sec < 0) return "—";
  if (sec < 60) return `${Math.round(sec)} s`;
  const m = Math.floor(sec / 60);
  if (m < 60) return `${m} min`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${h} h ${String(m % 60).padStart(2, "0")}`;
  return `${Math.floor(h / 24)} j ${h % 24} h`;
}

export const runtime = (min: number | null | undefined) =>
  !min ? null : min >= 60 ? `${Math.floor(min / 60)} h ${String(min % 60).padStart(2, "0")}` : `${min} min`;

export function relTime(ts: number | null | undefined): string {
  if (!ts) return "—";
  const ms = ts > 1e12 ? ts : ts * 1000;
  const diff = (Date.now() - ms) / 1000;
  const rtf = new Intl.RelativeTimeFormat("fr", { numeric: "auto" });
  if (Math.abs(diff) < 60) return "à l'instant";
  if (Math.abs(diff) < 3600) return rtf.format(-Math.round(diff / 60), "minute");
  if (Math.abs(diff) < 86400) return rtf.format(-Math.round(diff / 3600), "hour");
  if (Math.abs(diff) < 86400 * 30) return rtf.format(-Math.round(diff / 86400), "day");
  return new Date(ms).toLocaleDateString("fr-FR", { day: "numeric", month: "short", year: "numeric" });
}

export const date = (s: string | null | undefined, opts: Intl.DateTimeFormatOptions = { day: "numeric", month: "long", year: "numeric" }) =>
  s ? new Date(s).toLocaleDateString("fr-FR", opts) : "—";

export const num = (n: number) => n.toLocaleString("fr-FR");

export const pct = (p: number) => `${(p * 100).toLocaleString("fr-FR", { maximumFractionDigits: p < 0.1 ? 1 : 0 })} %`;

export const epCode = (s?: number | null, e?: number | null) =>
  s != null && e != null ? `S${String(s).padStart(2, "0")}E${String(e).padStart(2, "0")}` : e != null ? `É${String(e).padStart(2, "0")}` : s != null ? `Saison ${s}` : "";

export const STATUS_LABEL: Record<string, string> = {
  queued: "En file",
  held: "En pause (file)",
  sending: "Envoi…",
  downloading: "Téléchargement",
  stalled: "Bloqué",
  paused: "En pause",
  queued_client: "En attente (client)",
  moving: "Déplacement…",
  completed: "Terminé",
  error: "Erreur",
  cancelled: "Annulé",
};

export const LANG_NAMES: Record<string, string> = {
  fr: "Français", en: "Anglais", es: "Espagnol", de: "Allemand", it: "Italien", ja: "Japonais", ko: "Coréen", zh: "Chinois", pt: "Portugais",
  ru: "Russe", hi: "Hindi", sv: "Suédois", da: "Danois", no: "Norvégien", nl: "Néerlandais", pl: "Polonais", tr: "Turc", th: "Thaï", cn: "Cantonais",
  fre: "Français", fra: "Français", eng: "Anglais", spa: "Espagnol", ger: "Allemand", deu: "Allemand", ita: "Italien", jpn: "Japonais", kor: "Coréen", und: "Indéterminée",
};
export const langName = (c: string) => LANG_NAMES[c.toLowerCase()] ?? c.toUpperCase();

/**
 * Turns the language tags declared in a release name into plain words.
 * MULTI only means "several audio tracks": French is listed only when the name says so.
 * Everything here is *declared*, never verified until the file is analysed.
 */
export function describeLanguages(tags: string[], originalLanguage: string): { audio: string[]; subs: string[] } {
  const vo = originalLanguage && originalLanguage !== "fr" ? langName(originalLanguage) : null;
  const audio: string[] = [];
  const subs: string[] = [];
  const add = (list: string[], v: string | null) => v && !list.includes(v) && list.push(v);
  const t = tags.map((x) => x.toUpperCase());
  const frenchVariants = t.filter((x) => ["VFF", "VFQ", "VFI"].includes(x));
  if (t.includes("VFF")) add(audio, "Français (France)");
  if (t.includes("VFQ")) add(audio, "Français (Québec)");
  if (t.includes("VFI")) add(audio, "Français (international)");
  if (t.includes("VF") && !frenchVariants.length) add(audio, "Français");
  if (t.includes("MULTI")) {
    // MULTI only says "several audio tracks". French is announced only when the name
    // states it (VF, VFF, VFQ, VF2, FRENCH…): international groups use MULTI for e.g. JA + EN.
    add(audio, vo ?? "Version originale");
    const frenchStated = frenchVariants.length > 0 || t.includes("VF");
    if (!frenchStated) add(audio, "autres langues non précisées");
  }
  if (t.includes("VO")) add(audio, vo ?? "Version originale");
  if (t.includes("VOSTFR")) {
    add(audio, vo ?? "Version originale");
    add(subs, "Français");
  }
  if (t.includes("VOSTEN")) {
    add(audio, vo ?? "Version originale");
    add(subs, "Anglais");
  }
  for (const x of ["Japonais", "Italien", "Espagnol", "Allemand"]) if (tags.includes(x)) add(audio, x);
  return { audio, subs };
}

export const cx = (...c: (string | false | null | undefined)[]) => c.filter(Boolean).join(" ");
