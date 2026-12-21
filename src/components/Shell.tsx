import { AnimatePresence, motion } from "framer-motion";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api } from "../lib/api";
import { cx, img } from "../lib/format";
import { useDebounced, useEvent, useInterval } from "../lib/hooks";
import { useApp, type RouteName } from "../stores/app";
import type { Download } from "../bindings/Download";
import type { Suggestion } from "../bindings/Suggestion";
import * as I from "./icons";
import { ease, Logo } from "./ui";

/* ------------------------------------------------------------------ navigation model */

type NavItem = { id: RouteName; label: string; icon: ReactNode; count?: number };

export const NAV: { group: string; items: NavItem[] }[] = [
  {
    group: "Général",
    items: [
      { id: "home", label: "Accueil", icon: <I.IconHome size={18} /> },
      { id: "explore", label: "Explorer", icon: <I.IconExplore size={18} /> },
      { id: "search", label: "Recherche", icon: <I.IconSearch size={18} /> },
      { id: "library", label: "Bibliothèque", icon: <I.IconLibrary size={18} /> },
      { id: "favorites", label: "Favoris", icon: <I.IconHeart size={18} /> },
      { id: "history", label: "Historique", icon: <I.IconHistory size={18} /> },
    ],
  },
  {
    group: "Médias",
    items: [
      { id: "movies", label: "Films", icon: <I.IconMovie size={18} /> },
      { id: "series", label: "Séries", icon: <I.IconSeries size={18} /> },
      { id: "anime", label: "Animés", icon: <I.IconAnime size={18} /> },
      { id: "downloads", label: "Téléchargements", icon: <I.IconDownload size={18} /> },
      { id: "queue", label: "File d'attente", icon: <I.IconQueue size={18} /> },
      { id: "download-history", label: "Historique des téléch.", icon: <I.IconClock size={18} /> },
    ],
  },
  {
    group: "Gestion avancée",
    items: [
      { id: "indexers", label: "Indexeurs", icon: <I.IconServer size={18} /> },
      { id: "clients", label: "Clients", icon: <I.IconPlug size={18} /> },
      { id: "subtitles", label: "Sous-titres", icon: <I.IconSubtitles size={18} /> },
      { id: "automations", label: "Automatisations", icon: <I.IconBolt size={18} /> },
      { id: "calendar", label: "Calendrier", icon: <I.IconCalendar size={18} /> },
    ],
  },
  {
    group: "Système",
    items: [
      { id: "stats", label: "Statistiques", icon: <I.IconChart size={18} /> },
      { id: "logs", label: "Logs", icon: <I.IconLogs size={18} /> },
      { id: "settings", label: "Paramètres", icon: <I.IconSettings size={18} /> },
      { id: "extensions", label: "Extensions", icon: <I.IconExtensions size={18} /> },
    ],
  },
];

/* ------------------------------------------------------------------ background */

export function DynamicBackground() {
  const settings = useApp((s) => s.settings);
  const backdrop = useApp((s) => s.backdrop);
  const setBackdrop = useApp((s) => s.setBackdrop);
  const enabled = settings?.general.dynamicBackground ?? true;
  const interval = (settings?.general.backgroundIntervalSecs ?? 45) * 1000;

  const next = async () => {
    try {
      const b = await api.background.next(useApp.getState().backdrop?.tmdbId ?? null);
      // preload before swapping so the crossfade is smooth
      const im = new Image();
      im.src = b.image;
      await im.decode().catch(() => undefined);
      setBackdrop(b);
    } catch {
      /* no poster available yet (TMDB not configured): keep the gradient */
    }
  };
  useEffect(() => {
    if (enabled) next();
    else setBackdrop(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled]);
  useInterval(() => enabled && document.visibilityState === "visible" && next(), enabled ? interval : null);
  useEvent(  "keepsy://library-changed", () => !backdrop && enabled && next());

  return (
    <div className="bg-layer" aria-hidden>
      <div className="bg-fallback" />
      <AnimatePresence>
        {enabled && backdrop && (
          <motion.div
            key={backdrop.image.length + backdrop.title}
            className="bg-img"
            style={{ backgroundImage: `url(${backdrop.image})` }}
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 2.2, ease: "easeInOut" }}
          />
        )}
      </AnimatePresence>
      <div className="bg-shade" />
    </div>
  );
}

/* ------------------------------------------------------------------ titlebar */

export function Titlebar() {
  const back = useApp((s) => s.back);
  const goBack = useApp((s) => s.goBack);
  const setPalette = useApp((s) => s.setPalette);
  const w = useMemo(() => {
    try {
      return getCurrentWindow();
    } catch {
      return null;
    }
  }, []);
  return (
    <div className="titlebar" data-tauri-drag-region>
      <div className="tb-nav">
        <button onClick={goBack} disabled={!back.length} aria-label="Retour" title="Retour (Alt+←)">
          <I.IconChevronLeft size={16} />
        </button>
      </div>
      <button className="tb-search" onClick={() => setPalette(true)}>
        <I.IconSearch size={14} />
        <span className="grow" style={{ textAlign: "left" }}>Rechercher un film, une série, une page…</span>
        <kbd>Ctrl K</kbd>
      </button>
      <div className="win">
        <button onClick={() => w?.minimize()} aria-label="Réduire">
          <svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 5h10" stroke="currentColor" /></svg>
        </button>
        <button onClick={() => w?.toggleMaximize()} aria-label="Agrandir">
          <svg width="10" height="10" viewBox="0 0 10 10"><rect x=".5" y=".5" width="9" height="9" fill="none" stroke="currentColor" /></svg>
        </button>
        <button className="close" onClick={() => w?.close()} aria-label="Fermer">
          <svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 0l10 10M10 0L0 10" stroke="currentColor" /></svg>
        </button>
      </div>
    </div>
  );
}

/* ------------------------------------------------------------------ sidebar */

export function Sidebar() {
  const route = useApp((s) => s.route);
  const go = useApp((s) => s.go);
  const settings = useApp((s) => s.settings);
  const save = useApp((s) => s.saveSettings);
  const collapsed = settings?.general.sidebarCollapsed ?? false;
  const [active, setActive] = useState(0);
  const [queued, setQueued] = useState(0);

  const refresh = (list: Download[]) => {
    setActive(list.filter((d) => ["downloading", "stalled", "sending", "queued_client", "paused"].includes(d.status)).length);
    setQueued(list.filter((d) => d.status === "queued" || d.status === "held").length);
  };
  useEffect(() => {
    api.downloads.list("current").then(refresh).catch(() => undefined);
  }, []);
  useEvent<Download[]>("keepsy://downloads", refresh);

  const counts: Partial<Record<RouteName, number>> = { downloads: active, queue: queued };

  return (
    <aside className="sidebar">
      <div className="brand">
        <Logo size={28} animated />
        <span className="brand-name">keepsy</span>
      </div>
      <nav className="nav-scroll">
        {NAV.map((g) => (
          <div className="nav-group" key={g.group}>
            <div className="nav-group-label">{g.group}</div>
            {g.items.map((it) => {
              const on = route.name === it.id;
              return (
                <button key={it.id} className={cx("nav-item", on && "active")} onClick={() => go(it.id)} title={collapsed ? it.label : undefined}>
                  {on && <motion.span layoutId="nav-pill" className="nav-pill" transition={{ duration: 0.32, ease }} />}
                  {it.icon}
                  <span className="nav-label">{it.label}</span>
                  {!!counts[it.id] && <span className="nav-count">{counts[it.id]}</span>}
                </button>
              );
            })}
          </div>
        ))}
      </nav>
      <div className="side-foot">
        <button className="nav-item" onClick={() => save((s) => ({ ...s, general: { ...s.general, sidebarCollapsed: !collapsed } }))} title="Réduire / agrandir le menu (Ctrl+B)">
          <I.IconSidebar size={18} />
          <span className="nav-label">{collapsed ? "Agrandir" : "Réduire le menu"}</span>
        </button>
      </div>
    </aside>
  );
}

/* ------------------------------------------------------------------ command palette */

export function CommandPalette() {
  const open = useApp((s) => s.paletteOpen);
  const setOpen = useApp((s) => s.setPalette);
  const go = useApp((s) => s.go);
  const openDetail = useApp((s) => s.openDetail);
  const [q, setQ] = useState("");
  const dq = useDebounced(q, 200);
  const [sugg, setSugg] = useState<Suggestion[]>([]);
  const [loading, setLoading] = useState(false);
  const [idx, setIdx] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (open) {
      setQ("");
      setIdx(0);
      setTimeout(() => inputRef.current?.focus(), 30);
    }
  }, [open]);

  useEffect(() => {
    if (dq.trim().length < 2) {
      setSugg([]);
      return;
    }
    let alive = true;
    setLoading(true);
    api.search
      .suggest(dq)
      .then((r) => alive && setSugg(r))
      .catch(() => alive && setSugg([]))
      .finally(() => alive && setLoading(false));
    return () => {
      alive = false;
    };
  }, [dq]);

  const pages = NAV.flatMap((g) => g.items).filter((i) => !q || i.label.toLowerCase().includes(q.toLowerCase()));
  type Entry = { key: string; run: () => void; node: ReactNode; group: string };
  const entries: Entry[] = [
    ...(q.trim().length >= 2
      ? [{ key: "full", group: "Recherche", run: () => go("search", { q }), node: <><I.IconSearch size={16} /> <span>Rechercher « {q} » partout</span></> }]
      : []),
    ...sugg.map((s) => ({
      key: `${s.item.mediaType}-${s.item.tmdbId}`,
      group: s.source === "library" ? "Dans votre bibliothèque" : "Titres",
      run: () => openDetail({ mediaType: s.item.mediaType as "movie" | "tv", tmdbId: s.item.tmdbId }),
      node: (
        <>
          {img(s.item.posterPath, "w92") ? <img src={img(s.item.posterPath, "w92")!} alt="" /> : <span style={{ width: 32 }} />}
          <span className="grow">
            <div style={{ fontWeight: 600 }}>{s.item.title}</div>
            <div className="muted" style={{ fontSize: 12 }}>
              {[s.item.mediaType === "movie" ? "Film" : s.item.isAnime ? "Animé" : "Série", s.item.year, s.item.originalTitle !== s.item.title ? s.item.originalTitle : null].filter(Boolean).join(" · ")}
            </div>
          </span>
        </>
      ),
    })),
    ...pages.slice(0, q ? 6 : 8).map((p) => ({ key: `page-${p.id}`, group: "Pages", run: () => go(p.id), node: <>{p.icon}<span>{p.label}</span></> })),
  ];

  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setIdx((i) => Math.min(entries.length - 1, i + 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setIdx((i) => Math.max(0, i - 1));
    } else if (e.key === "Enter") {
      entries[idx]?.run();
      setOpen(false);
    } else if (e.key === "Escape") setOpen(false);
  };

  let lastGroup = "";
  return (
    <AnimatePresence>
      {open && (
        <>
          <motion.div className="modal-backdrop" style={{ zIndex: 149 }} initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} onClick={() => setOpen(false)} />
          <motion.div className="palette" initial={{ opacity: 0, y: -12, scale: 0.98 }} animate={{ opacity: 1, y: 0, scale: 1 }} exit={{ opacity: 0, y: -8, scale: 0.98 }} transition={{ duration: 0.2, ease }}>
            <div style={{ position: "relative" }}>
              <span style={{ position: "absolute", left: 20, top: 20, color: "var(--text-3)" }}>{loading ? <span className="spinner" /> : <I.IconSearch size={18} />}</span>
              <input ref={inputRef} value={q} onChange={(e) => { setQ(e.target.value); setIdx(0); }} onKeyDown={onKey} placeholder="Titre, série, animé, page…" aria-label="Recherche globale" />
            </div>
            <div className="palette-results">
              {entries.map((en, i) => {
                const header = en.group !== lastGroup ? <div className="palette-group">{en.group}</div> : null;
                lastGroup = en.group;
                return (
                  <div key={en.key}>
                    {header}
                    <button className={cx("palette-item", i === idx && "active")} onMouseEnter={() => setIdx(i)} onClick={() => { en.run(); setOpen(false); }}>
                      {en.node}
                    </button>
                  </div>
                );
              })}
              {!entries.length && <div className="muted" style={{ padding: 16 }}>Aucun résultat.</div>}
            </div>
          </motion.div>
        </>
      )}
    </AnimatePresence>
  );
}
