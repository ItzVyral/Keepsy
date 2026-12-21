import { AnimatePresence, motion } from "framer-motion";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useLayoutEffect, useRef, useState, type ButtonHTMLAttributes, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { cx, img } from "../lib/format";
import { useApp } from "../stores/app";
import { IconAlert, IconClose, IconHeart, IconInfo, IconStar, IconTickCircle } from "./icons";

export const ease = [0.22, 1, 0.36, 1] as const;

/* ------------------------------------------------------------------ logo */

/** Keepsy « Écrin » mark. The play triangle takes the dynamic accent. */
export function Logo({ size = 28, animated = false }: { size?: number; animated?: boolean }) {
  return (
    <svg width={size} height={size} viewBox="0 0 512 512" aria-hidden className={animated ? "logo-anim" : undefined}>
      <g className="logo-dial">
        <polygon points="186,72 326,72 440,186 440,326 326,440 186,440 72,326 72,186" fill="none" stroke="var(--text)" strokeWidth="40" strokeLinejoin="miter" />
        <g fill="var(--text)">
          <rect x="244" y="96" width="24" height="34" />
          <rect x="244" y="382" width="24" height="34" />
          <rect x="96" y="244" width="34" height="24" />
          <rect x="382" y="244" width="34" height="24" />
        </g>
      </g>
      <polygon points="212,176 340,256 212,336" fill="var(--accent)" style={{ transition: "fill 1.2s var(--ease)" }} />
    </svg>
  );
}

/* ------------------------------------------------------------------ buttons */

type BtnProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "default" | "primary" | "ghost" | "danger" | "cream";
  size?: "sm" | "md" | "lg";
  icon?: ReactNode;
  loading?: boolean;
  iconOnly?: boolean;
};

export function Button({ variant = "default", size = "md", icon, loading, iconOnly, className, children, disabled, ...rest }: BtnProps) {
  return (
    <button
      className={cx("btn", variant !== "default" && variant, size !== "md" && size, iconOnly && "icon", className)}
      disabled={disabled || loading}
      {...rest}
    >
      {loading ? <span className="spinner" style={{ width: 14, height: 14 }} /> : icon}
      {!iconOnly && children}
    </button>
  );
}

export function Switch({ checked, onChange, disabled, label }: { checked: boolean; onChange: (v: boolean) => void; disabled?: boolean; label?: string }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      className="switch"
      disabled={disabled}
      onClick={() => onChange(!checked)}
      style={disabled ? { opacity: 0.4 } : undefined}
    />
  );
}

export function Segmented<T extends string>({ value, options, onChange, id }: { value: T; options: { value: T; label: ReactNode }[]; onChange: (v: T) => void; id: string }) {
  return (
    <div className="segmented" role="group">
      {options.map((o) => (
        <button key={o.value} aria-pressed={o.value === value} onClick={() => onChange(o.value)} type="button">
          {o.value === value && <motion.span layoutId={`seg-${id}`} className="seg-pill" transition={{ duration: 0.25, ease }} />}
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function Tabs<T extends string>({ value, tabs, onChange, id }: { value: T; tabs: { value: T; label: ReactNode; count?: number }[]; onChange: (v: T) => void; id: string }) {
  return (
    <div className="tabs" role="tablist">
      {tabs.map((t) => (
        <button key={t.value} role="tab" aria-selected={t.value === value} onClick={() => onChange(t.value)}>
          {t.label}
          {t.count != null && t.count > 0 && <span className="count">{t.count}</span>}
          {t.value === value && <motion.span layoutId={`tab-${id}`} className="tab-line" transition={{ duration: 0.25, ease }} />}
        </button>
      ))}
    </div>
  );
}

export function Field({ label, hint, children, error }: { label?: ReactNode; hint?: ReactNode; children: ReactNode; error?: string | null }) {
  return (
    <div className="field">
      {label && <label>{label}</label>}
      {children}
      {error ? <div className="hint" style={{ color: "var(--err)" }}>{error}</div> : hint ? <div className="hint">{hint}</div> : null}
    </div>
  );
}

export function Badge({ children, tone, title }: { children: ReactNode; tone?: "accent" | "ok" | "warn" | "err" | "outline"; title?: string }) {
  return (
    <span className={cx("badge", tone)} title={title}>
      {children}
    </span>
  );
}

export function Progress({ value, indeterminate, height }: { value: number; indeterminate?: boolean; height?: number }) {
  return (
    <div className={cx("progress", indeterminate && "indeterminate")} style={height ? { height } : undefined}>
      <span style={{ width: `${Math.max(0, Math.min(1, value)) * 100}%` }} />
    </div>
  );
}

export const Spinner = ({ size = 18 }: { size?: number }) => <span className="spinner" style={{ width: size, height: size }} />;

export const Skeleton = ({ w, h, r }: { w?: number | string; h?: number | string; r?: number }) => (
  <div className="skeleton" style={{ width: w ?? "100%", height: h ?? 14, borderRadius: r }} />
);

/* ------------------------------------------------------------------ states */

/** Empty state illustrated with the Écrin dial. */
export function Empty({ title, children, action, icon }: { title: string; children?: ReactNode; action?: ReactNode; icon?: ReactNode }) {
  return (
    <motion.div className="empty" initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} transition={{ duration: 0.35, ease }}>
      <div className="empty-art">
        {icon ?? (
          <svg viewBox="0 0 512 512" width="96" height="96">
            <polygon points="186,72 326,72 440,186 440,326 326,440 186,440 72,326 72,186" fill="none" stroke="var(--line-strong)" strokeWidth="24" />
            <polygon points="212,176 340,256 212,336" fill="var(--accent)" opacity="0.5" />
          </svg>
        )}
      </div>
      <h3>{title}</h3>
      {children && <p>{children}</p>}
      {action}
    </motion.div>
  );
}

export function Callout({ tone = "info", children }: { tone?: "info" | "warn" | "err"; children: ReactNode }) {
  return (
    <div className={cx("callout", tone)}>
      {tone === "info" ? <IconInfo size={18} /> : <IconAlert size={18} />}
      <div>{children}</div>
    </div>
  );
}

export function ErrorState({ message, onRetry }: { message: string; onRetry?: () => void }) {
  const go = useApp((s) => s.go);
  const noIndexer = /aucun indexeur/i.test(message);
  const notConfigured = !noIndexer && /n'est pas (configuré|activé)|Paramètres/i.test(message);
  return (
    <Empty title={noIndexer ? "Aucun indexeur dans Prowlarr" : notConfigured ? "Configuration nécessaire" : "Une erreur est survenue"}>
      {message}
      <span style={{ display: "flex", gap: 8, justifyContent: "center", marginTop: 14 }}>
        {noIndexer && <Button variant="primary" onClick={() => openUrl("http://localhost:9696/indexers").catch(() => go("indexers"))}>Ouvrir Prowlarr</Button>}
        {notConfigured && <Button variant="primary" onClick={() => go("settings", { tab: "integrations" })}>Ouvrir les intégrations</Button>}
        {onRetry && <Button onClick={onRetry}>Réessayer</Button>}
      </span>
    </Empty>
  );
}

/* ------------------------------------------------------------------ modal */

export function Modal({ open, onClose, children, wide, label }: { open: boolean; onClose: () => void; children: ReactNode; wide?: boolean; label?: string }) {
  useEffect(() => {
    if (!open) return;
    const h = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, [open, onClose]);
  return (
    <AnimatePresence>
      {open && (
        <motion.div className="modal-backdrop" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: 0.18 }} onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
          <motion.div
            className={cx("modal", wide && "wide")}
            role="dialog"
            aria-modal
            aria-label={label}
            initial={{ opacity: 0, y: 16, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 10, scale: 0.98 }}
            transition={{ duration: 0.26, ease }}
          >
            {children}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

export function ModalHead({ title, sub, onClose }: { title: ReactNode; sub?: ReactNode; onClose: () => void }) {
  return (
    <div className="modal-head">
      <div className="grow">
        <h3>{title}</h3>
        {sub && <div className="muted" style={{ marginTop: 4, fontSize: 13 }}>{sub}</div>}
      </div>
      <Button variant="ghost" size="sm" iconOnly icon={<IconClose size={18} />} onClick={onClose} aria-label="Fermer" />
    </div>
  );
}

export function ConfirmHost() {
  const c = useApp((s) => s.confirm);
  const answer = useApp((s) => s.answer);
  return (
    <Modal open={!!c} onClose={() => answer(false)} label="Confirmation">
      {c && (
        <>
          <ModalHead title={c.title} onClose={() => answer(false)} />
          <p style={{ color: "var(--text-2)", lineHeight: 1.6 }}>{c.message}</p>
          <div className="modal-foot">
            <Button onClick={() => answer(false)}>Annuler</Button>
            <Button variant={c.danger ? "danger" : "primary"} className={c.danger ? "solid" : undefined} onClick={() => answer(true)} autoFocus>
              {c.confirmLabel ?? "Confirmer"}
            </Button>
          </div>
        </>
      )}
    </Modal>
  );
}

export function Toaster() {
  const toasts = useApp((s) => s.toasts);
  const dismiss = useApp((s) => s.dismiss);
  return (
    <div className="toasts" aria-live="polite">
      <AnimatePresence initial={false}>
        {toasts.map((t) => (
          <motion.div
            key={t.id}
            layout
            className={cx("toast", t.kind)}
            initial={{ opacity: 0, x: 40, scale: 0.96 }}
            animate={{ opacity: 1, x: 0, scale: 1 }}
            exit={{ opacity: 0, x: 40, scale: 0.96 }}
            transition={{ duration: 0.28, ease }}
            onClick={() => dismiss(t.id)}
          >
            <div className="t-icon">{t.kind === "success" ? <IconTickCircle size={18} /> : t.kind === "info" ? <IconInfo size={18} /> : <IconAlert size={18} />}</div>
            <div className="grow">
              <div className="t-title">{t.title}</div>
              {t.message && <div className="t-msg">{t.message}</div>}
            </div>
          </motion.div>
        ))}
      </AnimatePresence>
    </div>
  );
}

/* ------------------------------------------------------------------ dropdown */

export function Menu({ trigger, children, align = "right" }: { trigger: (open: () => void) => ReactNode; children: (close: () => void) => ReactNode; align?: "left" | "right" }) {
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<{ top?: number; bottom?: number; left?: number; right?: number }>({});
  const ref = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  // Rendered in a portal with fixed positioning: never clipped by a scrolling or overflow:hidden parent.
  const place = () => {
    const r = ref.current?.getBoundingClientRect();
    if (!r) return;
    const below = window.innerHeight - r.bottom;
    const vertical = below < 260 && r.top > below ? { bottom: window.innerHeight - r.top + 6 } : { top: r.bottom + 6 };
    const horizontal = align === "right" ? { right: window.innerWidth - r.right } : { left: r.left };
    setPos({ ...vertical, ...horizontal });
  };

  useEffect(() => {
    if (!open) return;
    const inside = (t: EventTarget | null) => !!(t && (ref.current?.contains(t as Node) || menuRef.current?.contains(t as Node)));
    const h = (e: MouseEvent) => !inside(e.target) && setOpen(false);
    const k = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    const close = (e: Event) => !inside(e.target) && setOpen(false);
    window.addEventListener("mousedown", h);
    window.addEventListener("keydown", k);
    window.addEventListener("resize", close);
    window.addEventListener("scroll", close, true);
    return () => {
      window.removeEventListener("mousedown", h);
      window.removeEventListener("keydown", k);
      window.removeEventListener("resize", close);
      window.removeEventListener("scroll", close, true);
    };
  }, [open]);

  return (
    <div ref={ref} style={{ display: "inline-flex" }}>
      {trigger(() => {
        place();
        setOpen((o) => !o);
      })}
      {createPortal(
        <AnimatePresence>
          {open && (
            <motion.div
              ref={menuRef}
              className="menu"
              style={{ position: "fixed", zIndex: 400, ...pos }}
              initial={{ opacity: 0, y: pos.bottom != null ? 6 : -6, scale: 0.97 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={{ opacity: 0, scale: 0.98 }}
              transition={{ duration: 0.16, ease }}
            >
              {children(() => setOpen(false))}
            </motion.div>
          )}
        </AnimatePresence>,
        document.body,
      )}
    </div>
  );
}

/* ------------------------------------------------------------------ page scaffolding */

export function Page({ title, sub, actions, children, hero }: { title: ReactNode; sub?: ReactNode; actions?: ReactNode; children: ReactNode; hero?: boolean }) {
  return (
    <div className={cx("page", hero && "page-hero")}>
      <header className="page-head">
        <div className="grow">
          <h1>{title}</h1>
          {sub && <div className="page-sub">{sub}</div>}
        </div>
        {actions && <div className="row">{actions}</div>}
      </header>
      {children}
    </div>
  );
}

export function SectionHead({ title, sub, actions }: { title: ReactNode; sub?: ReactNode; actions?: ReactNode }) {
  return (
    <div className="section-head">
      <div className="grow">
        <h2>{title}</h2>
        {sub && <div className="sub">{sub}</div>}
      </div>
      {actions}
    </div>
  );
}

/* ------------------------------------------------------------------ posters */

export interface PosterLike {
  title: string;
  posterPath: string | null;
  year?: number | null;
  vote?: number | null;
}

export function Poster({ item, onClick, rank, badge, sub, favorite, width }: { item: PosterLike; onClick?: () => void; rank?: number; badge?: ReactNode; sub?: ReactNode; favorite?: boolean; width?: number }) {
  const src = img(item.posterPath, "w342");
  const [loaded, setLoaded] = useState(false);
  return (
    <motion.button
      className="poster"
      onClick={onClick}
      style={width ? { width } : undefined}
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.4, ease }}
      whileHover={{ y: -4 }}
      title={item.title}
    >
      <div className="poster-img">
        {src ? <img src={src} alt="" loading="lazy" onLoad={() => setLoaded(true)} style={{ opacity: loaded ? 1 : 0 }} /> : <div className="poster-fallback">{item.title}</div>}
        {!loaded && src && <div className="skeleton" style={{ position: "absolute", inset: 0, borderRadius: 0 }} />}
        {rank != null && <span className="poster-rank">{rank}</span>}
        {favorite && <span className="poster-fav"><IconHeart size={14} weight="Filled" /></span>}
        {badge && <span className="poster-badge">{badge}</span>}
      </div>
      <div className="poster-title truncate">{item.title}</div>
      <div className="poster-sub">
        {sub ?? (
          <>
            {item.year ?? ""}
            {item.vote ? (
              <span className="row gap-4" style={{ display: "inline-flex", marginLeft: 8 }}>
                <IconStar size={11} weight="Filled" /> {item.vote.toFixed(1)}
              </span>
            ) : null}
          </>
        )}
      </div>
    </motion.button>
  );
}

export function PosterRow({ children }: { children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const [edges, setEdges] = useState({ l: false, r: false });
  const update = () => {
    const el = ref.current;
    if (!el) return;
    setEdges({ l: el.scrollLeft > 4, r: el.scrollLeft + el.clientWidth < el.scrollWidth - 4 });
  };
  useLayoutEffect(update, [children]);
  const scroll = (d: number) => ref.current?.scrollBy({ left: d * (ref.current.clientWidth * 0.8), behavior: "smooth" });
  return (
    <div className="poster-row-wrap">
      {edges.l && <button className="row-nav left" onClick={() => scroll(-1)} aria-label="Précédent">‹</button>}
      <div className="poster-row" ref={ref} onScroll={update}>
        {children}
      </div>
      {edges.r && <button className="row-nav right" onClick={() => scroll(1)} aria-label="Suivant">›</button>}
    </div>
  );
}

export function StatTile({ label, value, sub, icon }: { label: string; value: ReactNode; sub?: ReactNode; icon?: ReactNode }) {
  return (
    <div className="stat">
      <div className="stat-label">
        {icon}
        {label}
      </div>
      <div className="stat-value tnum">{value}</div>
      {sub && <div className="stat-sub">{sub}</div>}
    </div>
  );
}
