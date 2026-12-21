import { AnimatePresence, motion } from "framer-motion";
import { useEffect, useMemo, useRef, useState } from "react";
import { api, errorMessage } from "../lib/api";
import { bytes, cx, date, describeLanguages, epCode, img, langName, relTime, runtime } from "../lib/format";
import { useAsync, useEvent } from "../lib/hooks";
import { confirmDialog, toast, toastError, useApp, type DetailTarget } from "../stores/app";
import { Badge, Button, Callout, Empty, ErrorState, Poster, PosterRow, Progress, SectionHead, Skeleton, Spinner, Tabs, ease } from "./ui";
import { SubtitleModal } from "./SubtitleModal";
import { ErrorBoundary } from "./ErrorBoundary";
import * as I from "./icons";
import type { DetailsResponse } from "../bindings/DetailsResponse";
import type { Episode } from "../bindings/Episode";
import type { ReleaseView } from "../bindings/ReleaseView";
import type { ReleaseBatch } from "../bindings/ReleaseBatch";
import type { ReleaseSearchRequest } from "../bindings/ReleaseSearchRequest";
import type { MediaFile } from "../bindings/MediaFile";

export function DetailSheet() {
  const detail = useApp((s) => s.detail);
  const close = useApp((s) => s.closeDetail);
  useEffect(() => {
    if (!detail) return;
    const h = (e: KeyboardEvent) => e.key === "Escape" && !useApp.getState().confirm && close();
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, [detail, close]);
  return (
    <AnimatePresence>
      {detail && (
        <>
          <motion.div className="sheet-backdrop" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} onClick={close} />
          <motion.aside className="sheet" initial={{ y: 24, scale: 0.985, opacity: 0 }} animate={{ y: 0, scale: 1, opacity: 1 }} exit={{ y: 16, scale: 0.985, opacity: 0 }} transition={{ duration: 0.34, ease }} key={`${detail.mediaType}-${detail.tmdbId}`}>
            <ErrorBoundary label="fiche" onReset={close}>
              <SheetContent target={detail} />
            </ErrorBoundary>
          </motion.aside>
        </>
      )}
    </AnimatePresence>
  );
}

function SheetContent({ target }: { target: DetailTarget }) {
  const close = useApp((s) => s.closeDetail);
  const [tab, setTab] = useState<"overview" | "download" | "files">(target.tab ?? "overview");
  const { data, error, loading, reload, setData } = useAsync(() => api.media.details(target.mediaType, target.tmdbId), [target.mediaType, target.tmdbId]);

  if (error) return <div className="sheet-scroll"><CloseBtn onClick={close} /><ErrorState message={error} onRetry={() => reload()} /></div>;
  if (loading || !data) {
    return (
      <div className="sheet-scroll" style={{ padding: 32 }}>
        <Skeleton h={300} r={18} />
        <div style={{ height: 20 }} />
        <Skeleton h={18} w="40%" />
        <div style={{ height: 10 }} />
        <Skeleton h={14} w="70%" />
      </div>
    );
  }
  const d = data.details;
  const s = d.summary;
  const backdrop = img(s.backdropPath, "w780");

  const toggleFav = async () => {
    try {
      const fav = await api.media.toggleFavorite(s);
      setData({ ...data, local: { ...data.local, favorite: fav } });
      toast({ kind: "success", title: fav ? "Ajouté aux favoris" : "Retiré des favoris", message: s.title });
    } catch (e) {
      toastError("Favoris", e);
    }
  };
  const sendArr = async () => {
    try {
      toast({ kind: "success", title: s.mediaType === "movie" ? "Radarr" : "Sonarr", message: await api.integrations.arrAdd(s.mediaType, s.tmdbId) });
    } catch (e) {
      toastError("Envoi impossible", e);
    }
  };

  return (
    <div className="sheet-scroll">
      <div className="sheet-hero">
        {backdrop && <div className="hero-bg" style={{ backgroundImage: `url(${backdrop})` }} />}
        <CloseBtn onClick={close} />
        <div className="sheet-poster">{s.posterPath && <img src={img(s.posterPath, "w342")!} alt="" />}</div>
        <div className="grow" style={{ paddingBottom: 4 }}>
          <div className="row gap-6 wrap" style={{ marginBottom: 10 }}>
            <Badge tone="accent">{s.isAnime ? "Animé" : s.mediaType === "movie" ? "Film" : "Série"}</Badge>
            {d.status && <Badge>{d.status}</Badge>}
            {data.local.fileCount > 0 && <Badge tone="ok"><I.IconCheck size={11} /> Dans la bibliothèque</Badge>}
            {data.local.activeDownloads > 0 && <Badge tone="warn">{data.local.activeDownloads} téléchargement(s) en cours</Badge>}
          </div>
          <h1 className="sheet-title">{s.title}</h1>
          {s.originalTitle !== s.title && <div className="muted" style={{ marginTop: 6 }}>{s.originalTitle}</div>}
          <div className="meta-line">
            {s.year && <span>{s.year}</span>}
            {runtime(s.runtime) && <span>{runtime(s.runtime)}</span>}
            {s.vote > 0 && <span className="row gap-4"><I.IconStar size={13} weight="Filled" /> {s.vote.toFixed(1)} <span className="muted">({s.voteCount.toLocaleString("fr-FR")})</span></span>}
            {d.numberOfSeasons != null && <span>{d.numberOfSeasons} saison(s) · {d.numberOfEpisodes} épisodes</span>}
            {s.genres.length > 0 && <span>{s.genres.join(", ")}</span>}
          </div>
          <div className="row wrap" style={{ marginTop: 18 }}>
            <Button variant="primary" icon={<I.IconDownload size={16} />} onClick={() => setTab("download")}>Télécharger</Button>
            <Button icon={<I.IconHeart size={16} weight={data.local.favorite ? "Filled" : "Outline"} />} onClick={toggleFav}>{data.local.favorite ? "Favori" : "Ajouter aux favoris"}</Button>
            <Button variant="ghost" icon={<I.IconExport size={16} />} onClick={sendArr}>Envoyer à {s.mediaType === "movie" ? "Radarr" : "Sonarr"}</Button>
          </div>
        </div>
      </div>

      <div className="sheet-body">
        <Tabs
          id="sheet"
          value={tab}
          onChange={setTab}
          tabs={[
            { value: "overview", label: "Aperçu" },
            { value: "download", label: "Télécharger" },
            { value: "files", label: "Fichiers", count: data.local.fileCount },
          ]}
        />
        <AnimatePresence mode="wait">
          <motion.div key={tab} initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }} transition={{ duration: 0.2 }}>
            {tab === "overview" && <Overview data={data} />}
            {tab === "download" && <DownloadPanel data={data} target={target} />}
            {tab === "files" && <FilesPanel data={data} onChanged={() => reload(true)} />}
          </motion.div>
        </AnimatePresence>
      </div>
    </div>
  );
}

const CloseBtn = ({ onClick }: { onClick: () => void }) => (
  <button onClick={onClick} aria-label="Fermer" style={{ position: "absolute", top: 16, right: 16, zIndex: 5, width: 36, height: 36, borderRadius: 10, background: "rgb(0 0 0 / .45)", display: "grid", placeItems: "center", backdropFilter: "blur(8px)" }}>
    <I.IconClose size={18} />
  </button>
);

/* ------------------------------------------------------------------ overview */

function Overview({ data }: { data: DetailsResponse }) {
  const d = data.details;
  const openDetail = useApp((s) => s.openDetail);
  return (
    <div className="col gap-20">
      {d.tagline && <div style={{ fontStyle: "italic", color: "var(--text-2)" }}>« {d.tagline} »</div>}
      <p className="selectable" style={{ lineHeight: 1.7, color: "var(--text-2)", maxWidth: "80ch" }}>{d.summary.overview || "Pas de synopsis disponible."}</p>
      <div className="grid-3">
        <Info label="Langues originales" value={d.spokenLanguages.join(", ") || "—"} hint="Selon TMDB — ce ne sont pas les pistes disponibles au téléchargement." />
        <Info label="Sortie" value={date(d.summary.releaseDate)} />
        <Info label="Identifiants" value={[d.imdbId, d.tvdbId ? `TVDB ${d.tvdbId}` : null, `TMDB ${d.summary.tmdbId}`].filter(Boolean).join(" · ")} />
      </div>
      {d.alternativeTitles.length > 0 && <Info label="Autres titres" value={d.alternativeTitles.slice(0, 8).join(" · ")} />}

      {d.seasons.length > 0 && (
        <section>
          <SectionHead title="Saisons" />
          <div className="poster-row" style={{ gridAutoColumns: 120 }}>
            {d.seasons.map((s) => (
              <div key={s.seasonNumber} className="poster" style={{ cursor: "default" }}>
                <div className="poster-img">{s.posterPath ? <img src={img(s.posterPath, "w185")!} alt="" /> : <div className="poster-fallback">{s.name}</div>}</div>
                <div className="poster-title truncate">{s.isSpecial ? "Spéciaux / OAV" : s.name}</div>
                <div className="poster-sub">{s.episodeCount} ép. {s.airDate ? `· ${s.airDate.slice(0, 4)}` : ""}</div>
              </div>
            ))}
          </div>
        </section>
      )}

      {d.cast.length > 0 && (
        <section>
          <SectionHead title="Distribution" />
          <div className="row wrap gap-14">
            {d.cast.map((c) => (
              <div key={c.name + c.character} className="row" style={{ width: 210 }}>
                <div style={{ width: 40, height: 40, borderRadius: 10, overflow: "hidden", background: "var(--surface-2)", flex: "none" }}>
                  {c.profilePath && <img src={img(c.profilePath, "w92")!} alt="" style={{ width: "100%", height: "100%", objectFit: "cover" }} />}
                </div>
                <div className="grow">
                  <div className="truncate" style={{ fontWeight: 600, fontSize: 13 }}>{c.name}</div>
                  <div className="truncate muted" style={{ fontSize: 12 }}>{c.character}</div>
                </div>
              </div>
            ))}
          </div>
        </section>
      )}

      {d.related.length > 0 && (
        <section>
          <SectionHead title="Films et OAV associés" sub="Titres d'animation japonais liés à cette série" />
          <PosterRow>{d.related.map((m) => <Poster key={m.tmdbId} item={m} onClick={() => openDetail({ mediaType: "movie", tmdbId: m.tmdbId })} />)}</PosterRow>
        </section>
      )}
      {d.recommendations.length > 0 && (
        <section>
          <SectionHead title="Dans le même esprit" />
          <PosterRow>{d.recommendations.map((m) => <Poster key={m.tmdbId} item={m} onClick={() => openDetail({ mediaType: m.mediaType as "movie", tmdbId: m.tmdbId })} />)}</PosterRow>
        </section>
      )}
    </div>
  );
}

const Info = ({ label, value, hint }: { label: string; value: string; hint?: string }) => (
  <div>
    <div className="label">{label}</div>
    <div style={{ marginTop: 4 }} className="selectable">{value}</div>
    {hint && <div className="hint" style={{ marginTop: 4 }}>{hint}</div>}
  </div>
);

/* ------------------------------------------------------------------ download panel */

const RES = ["480p", "720p", "1080p", "1440p", "2160p"];
const SOURCES = ["WEB-DL", "WEBRip", "BluRay", "Remux", "HDTV"];
const LANGS = ["VF", "VFF", "VFQ", "MULTI", "VOSTFR", "VO", "VOSTEN"];

interface Filters {
  res: string[];
  src: string[];
  lang: string[];
  exact: boolean;
  sort: "score" | "seeders" | "size";
}

function applyFilters(list: ReleaseView[], f: Filters) {
  return list
    .filter((r) => !f.res.length || (r.info.resolution && f.res.includes(r.info.resolution)))
    .filter((r) => !f.src.length || (r.info.source && f.src.includes(r.info.source)))
    .filter((r) => !f.lang.length || r.info.languages.some((l) => f.lang.includes(l) || (l === "MULTI" && f.lang.includes("VF"))))
    .filter((r) => !f.exact || r.matchesRequest)
    .sort((a, b) => (f.sort === "seeders" ? Number(b.seeders ?? 0) - Number(a.seeders ?? 0) : f.sort === "size" ? b.size - a.size : b.score - a.score));
}

function Chips({ all, value, onChange }: { all: string[]; value: string[]; onChange: (v: string[]) => void }) {
  return (
    <div className="row wrap gap-6">
      {all.map((x) => (
        <button key={x} className="chip" aria-pressed={value.includes(x)} onClick={() => onChange(value.includes(x) ? value.filter((y) => y !== x) : [...value, x])}>
          {x}
        </button>
      ))}
    </div>
  );
}

function FilterBar({ f, setF }: { f: Filters; setF: (f: Filters) => void }) {
  return (
    <div className="card col gap-14" style={{ padding: 14 }}>
      <div className="row wrap gap-20">
        <div className="col gap-6"><span className="label">Résolution</span><Chips all={RES} value={f.res} onChange={(res) => setF({ ...f, res })} /></div>
        <div className="col gap-6"><span className="label">Qualité</span><Chips all={SOURCES} value={f.src} onChange={(src) => setF({ ...f, src })} /></div>
      </div>
      <div className="row wrap gap-20">
        <div className="col gap-6"><span className="label">Langue (déclarée)</span><Chips all={LANGS} value={f.lang} onChange={(lang) => setF({ ...f, lang })} /></div>
        <div className="spacer" />
        <label className="row gap-6" style={{ fontSize: 13 }}>
          <input type="checkbox" checked={f.exact} onChange={(e) => setF({ ...f, exact: e.target.checked })} /> Correspondance exacte
        </label>
        <select className="select" style={{ width: 150 }} value={f.sort} onChange={(e) => setF({ ...f, sort: e.target.value as Filters["sort"] })} aria-label="Trier">
          <option value="score">Recommandées</option>
          <option value="seeders">Sources (seeders)</option>
          <option value="size">Taille</option>
        </select>
      </div>
    </div>
  );
}

function ReleaseRow({ r, onPick, busy, originalLanguage }: { r: ReleaseView; onPick: () => void; busy?: boolean; originalLanguage: string }) {
  const age = r.publishDate ? relTime(Date.parse(r.publishDate)) : null;
  const langs = describeLanguages(r.info.languages, originalLanguage);
  return (
    <div className="release">
      <div className="col gap-6" style={{ minWidth: 0 }}>
        <div className="release-title">{r.title}</div>
        <div className="row wrap gap-6">
          {r.info.resolution && <Badge tone="accent">{r.info.resolution}</Badge>}
          {r.info.source && <Badge>{r.info.source}</Badge>}
          {r.info.videoCodec && <Badge>{r.info.videoCodec}</Badge>}
          {r.info.hdr.map((h) => <Badge key={h}>{h}</Badge>)}
          {r.info.audio && <Badge>{r.info.audio}</Badge>}
          {r.info.languages.map((l) => <Badge key={l} tone="outline" title="Déclarée dans le nom de la source, non vérifiée">{l}</Badge>)}
          {!r.info.languages.length && <Badge tone="outline" title="Le nom de la source n'indique aucune langue">Langue non indiquée</Badge>}
          {r.info.fullSeason && <Badge tone="warn">Saison complète</Badge>}
          {r.info.episodes.length > 1 && <Badge tone="warn">Épisodes {r.info.episodes[0]}–{r.info.episodes[r.info.episodes.length - 1]}</Badge>}
          {!r.matchesRequest && <Badge tone="warn" title="Le nom ne correspond pas exactement à la demande">Approximatif</Badge>}
        </div>
        {(langs.audio.length > 0 || langs.subs.length > 0) && (
          <div style={{ fontSize: 12.5, color: "var(--text-2)" }} title="Déduit du nom de la source, non vérifié : les pistes réelles sont confirmées après téléchargement (onglet Fichiers › Analyser).">
            {langs.audio.length > 0 && <>Audio annoncé : <b>{langs.audio.join(" + ")}</b></>}
            {langs.subs.length > 0 && <>{langs.audio.length ? " · " : ""}Sous-titres : <b>{langs.subs.join(", ")}</b></>}
            <span className="muted"> (non vérifié)</span>
          </div>
        )}
        <div className="muted" style={{ fontSize: 12 }}>
          {r.indexer} · {bytes(r.size)} · {r.seeders ?? "?"} seeders / {r.leechers ?? "?"} leechers{age ? ` · ${age}` : ""}{r.info.group ? ` · ${r.info.group}` : ""}
        </div>
      </div>
      <div className="row">
        <Button variant="primary" size="sm" icon={<I.IconDownload size={14} />} onClick={onPick} loading={busy}>Télécharger</Button>
      </div>
    </div>
  );
}

function DownloadPanel({ data, target }: { data: DetailsResponse; target: DetailTarget }) {
  const d = data.details;
  const isTv = d.summary.mediaType === "tv";
  const settings = useApp((s) => s.settings);
  const [f, setF] = useState<Filters>({ res: [], src: [], lang: [], exact: true, sort: "score" });
  return (
    <div className="col gap-14">
      <Callout>
        Les sources viennent de vos indexeurs (Prowlarr) et sont envoyées à votre client (qBittorrent). La langue et la qualité affichées sont <b>déclarées par le nom de la source</b>.
        Les pistes réelles sont vérifiées après téléchargement, depuis l'onglet Fichiers. Ne téléchargez que des contenus que vous avez le droit d'obtenir.
      </Callout>
      <FilterBar f={f} setF={setF} />
      {isTv ? <SeriesDownload data={data} filters={f} target={target} /> : <MovieDownload data={data} filters={f} />}
      {settings && settings.network.perDownloadLimit > 0 && (
        <div className="hint">Limite par téléchargement : {settings.network.perDownloadLimit} Kio/s (modifiable dans Paramètres › Réseau).</div>
      )}
    </div>
  );
}

/** Runs a release search and streams partial results (one batch per indexer) as they arrive. */
function useReleaseStream() {
  const handlers = useRef(new Map<string, (b: ReleaseBatch) => void>());
  useEvent<ReleaseBatch>("keepsy://release-batch", (b) => handlers.current.get(b.searchId)?.(b));
  return async (req: Partial<ReleaseSearchRequest>, onBatch: (b: ReleaseBatch) => void) => {
    const searchId = crypto.randomUUID();
    handlers.current.set(searchId, onBatch);
    try {
      return await api.releases.search({ ...req, searchId });
    } finally {
      handlers.current.delete(searchId);
    }
  };
}

const mergeReleases = (prev: ReleaseView[] | undefined, add: ReleaseView[]) => {
  if (!add.length) return prev ?? [];
  const ids = new Set((prev ?? []).map((r) => r.id));
  return [...(prev ?? []), ...add.filter((r) => !ids.has(r.id))].sort((a, b) => b.score - a.score);
};

function SearchProgress({ done, total }: { done: number; total: number }) {
  if (!total || done >= total) return null;
  return (
    <div className="row" style={{ fontSize: 12.5 }}>
      <Spinner size={13} />
      <span className="muted">{done}/{total} réponses d'indexeurs, les autres arrivent…</span>
      <div className="grow" style={{ maxWidth: 220 }}><Progress value={done / total} height={4} /></div>
    </div>
  );
}

function useEnqueue(data: DetailsResponse) {
  const [busy, setBusy] = useState<string | null>(null);
  const enqueue = async (r: ReleaseView, season?: number | null, episode?: number | null) => {
    setBusy(r.id);
    try {
      await api.downloads.enqueue({ releaseId: r.id, tmdbId: data.details.summary.tmdbId, mediaType: data.details.summary.mediaType, season: season ?? null, episode: episode ?? null, dlLimit: null, priority: null });
      toast({ kind: "success", title: "Ajouté à la file", message: r.title });
      return true;
    } catch (e) {
      toastError("Ajout impossible", e);
      return false;
    } finally {
      setBusy(null);
    }
  };
  return { busy, enqueue };
}

function MovieDownload({ data, filters }: { data: DetailsResponse; filters: Filters }) {
  const [res, setRes] = useState<ReleaseView[] | null>(null);
  const [queries, setQueries] = useState<string[]>([]);
  const [err, setErr] = useState<string | null>(null);
  const [skipped, setSkipped] = useState<string[]>([]);
  const [progress, setProgress] = useState({ done: 0, total: 0 });
  const [loading, setLoading] = useState(false);
  const [custom, setCustom] = useState("");
  const { busy, enqueue } = useEnqueue(data);
  const stream = useReleaseStream();

  const search = async (customQuery?: string) => {
    setLoading(true);
    setErr(null);
    setRes([]);
    setSkipped([]);
    setProgress({ done: 0, total: 0 });
    try {
      const r = await stream({ tmdbId: data.details.summary.tmdbId, mediaType: "movie", season: null, episode: null, customQuery: customQuery || null }, (b) => {
        setProgress({ done: b.done, total: b.total });
        setRes((p) => mergeReleases(p ?? [], b.releases));
      });
      setRes(r.releases);
      setQueries(r.queries);
      setSkipped(r.errors);
    } catch (e) {
      setErr(errorMessage(e));
      setRes(null);
    } finally {
      setLoading(false);
    }
  };
  useEffect(() => {
    search();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const list = useMemo(() => (res ? applyFilters(res, filters) : []), [res, filters]);

  return (
    <>
      <div className="row">
        <input className="input" placeholder={queries.join("  ·  ") || "Requête personnalisée"} value={custom} onChange={(e) => setCustom(e.target.value)} onKeyDown={(e) => e.key === "Enter" && search(custom)} />
        <Button onClick={() => search(custom)} icon={<I.IconRefresh size={15} />} loading={loading}>Rechercher</Button>
      </div>
      {err && <ErrorState message={err} onRetry={() => search()} />}
      {loading && !progress.total && <div className="row" style={{ padding: 12, justifyContent: "center" }}><Spinner /> <span className="muted">Interrogation des indexeurs…</span></div>}
      {loading && <SearchProgress done={progress.done} total={progress.total} />}
      {res && (res.length > 0 || !loading) && (
        <>
          <div className="muted" style={{ fontSize: 12.5 }}>{list.length} source(s) affichée(s) sur {res.length}</div>
          {list.length ? (
            <div className="list">{list.slice(0, 80).map((r) => <ReleaseRow key={r.id} r={r} busy={busy === r.id} onPick={() => enqueue(r)} originalLanguage={data.details.summary.originalLanguage} />)}</div>
          ) : (
            !loading && <Empty title="Aucune source ne correspond">Élargissez les filtres ou essayez une requête personnalisée (titre original, année…).</Empty>
          )}
        </>
      )}
      {!loading && skipped.length > 0 && <div className="hint">Indexeurs sans réponse : {skipped.join(" · ")}</div>}
    </>
  );
}

type Sel = Record<number, Set<number>>;

function SeriesDownload({ data, filters, target }: { data: DetailsResponse; filters: Filters; target: DetailTarget }) {
  const d = data.details;
  const seasons = d.seasons.filter((s) => s.episodeCount > 0);
  const [season, setSeason] = useState<number>(target?.season ?? seasons.find((s) => !s.isSpecial)?.seasonNumber ?? 1);
  const [sel, setSel] = useState<Sel>(() => (target?.season != null && target.episode != null ? { [target.season]: new Set([target.episode]) } : {}));
  const [packs, setPacks] = useState<Set<number>>(new Set());
  const [lastClick, setLastClick] = useState<number | null>(null);
  const eps = useAsync(() => api.media.season(d.summary.tmdbId, season), [season]);
  const onDisk = new Set(data.local.episodesOnDisk.map((e) => `${e.season}-${e.episode}`));

  const toggle = (n: number, shift: boolean) => {
    setSel((prev) => {
      const cur = new Set(prev[season] ?? []);
      if (shift && lastClick != null) {
        const [a, b] = [Math.min(lastClick, n), Math.max(lastClick, n)];
        for (let i = a; i <= b; i++) cur.add(i);
      } else if (cur.has(n)) cur.delete(n);
      else cur.add(n);
      return { ...prev, [season]: cur };
    });
    setLastClick(n);
  };
  const allEps = eps.data?.map((e) => e.episodeNumber) ?? [];
  const curSel = sel[season] ?? new Set<number>();
  const allSelected = allEps.length > 0 && allEps.every((e) => curSel.has(e));
  const setAll = (on: boolean) => setSel((p) => ({ ...p, [season]: on ? new Set(allEps) : new Set() }));
  const togglePack = (s: number) => setPacks((p) => { const n = new Set(p); n.has(s) ? n.delete(s) : n.add(s); return n; });
  const selectMissing = () => setSel((p) => ({ ...p, [season]: new Set(allEps.filter((e) => !onDisk.has(`${season}-${e}`))) }));

  const requests = [
    ...[...packs].map((s) => ({ key: `S${s}`, label: `Saison ${s} complète`, season: s, episode: null as number | null })),
    ...Object.entries(sel).flatMap(([s, set]) => [...set].sort((a, b) => a - b).map((e) => ({ key: `S${s}E${e}`, label: epCode(Number(s), e), season: Number(s), episode: e as number | null }))),
  ];

  return (
    <div className="col gap-14">
      <div className="row wrap gap-6">
        {seasons.map((s) => (
          <button key={s.seasonNumber} className="chip" aria-pressed={s.seasonNumber === season} onClick={() => setSeason(s.seasonNumber)}>
            {s.isSpecial ? "Spéciaux / OAV" : `Saison ${s.seasonNumber}`}
            {(sel[s.seasonNumber]?.size ?? 0) > 0 && <span className="count">{sel[s.seasonNumber].size}</span>}
            {packs.has(s.seasonNumber) && <I.IconLayers size={13} />}
          </button>
        ))}
      </div>

      <div className="row wrap">
        <Button size="sm" onClick={() => setAll(!allSelected)}>{allSelected ? "Tout désélectionner" : "Tout sélectionner"}</Button>
        <Button size="sm" onClick={selectMissing}>Sélectionner les manquants</Button>
        <Button size="sm" variant={packs.has(season) ? "primary" : "default"} icon={<I.IconLayers size={14} />} onClick={() => togglePack(season)}>
          {packs.has(season) ? "Pack de saison ajouté" : "Chercher un pack de la saison"}
        </Button>
        <span className="hint">Astuce : Maj + clic pour sélectionner une plage d'épisodes.</span>
      </div>

      <div className="card" style={{ padding: 6, maxHeight: 360, overflowY: "auto" }}>
        {eps.loading && <div style={{ padding: 16 }}><Skeleton h={50} /></div>}
        {eps.error && <ErrorState message={eps.error} />}
        {eps.data?.map((e: Episode) => {
          const on = curSel.has(e.episodeNumber);
          const has = onDisk.has(`${season}-${e.episodeNumber}`);
          const future = e.airDate ? e.airDate > new Date().toISOString().slice(0, 10) : false;
          return (
            <div key={e.episodeNumber} className={cx("ep-row", on && "selected")} onClick={(ev) => toggle(e.episodeNumber, ev.shiftKey)} role="checkbox" aria-checked={on}>
              <span className={cx("checkbox", on && "on")}>{on && <I.IconCheck size={12} />}</span>
              <div className="ep-still">{e.stillPath && <img src={img(e.stillPath, "w185")!} alt="" loading="lazy" />}</div>
              <div style={{ minWidth: 0 }}>
                <div className="row gap-6">
                  <span className="muted tnum" style={{ fontSize: 12 }}>{epCode(e.seasonNumber, e.episodeNumber)}</span>
                  <span className="truncate" style={{ fontWeight: 600 }}>{e.name}</span>
                </div>
                <div className="muted clamp-2" style={{ fontSize: 12 }}>{e.overview}</div>
              </div>
              <div className="row gap-6">
                {has && <Badge tone="ok">Sur le disque</Badge>}
                {future && <Badge>{date(e.airDate, { day: "numeric", month: "short" })}</Badge>}
                {!future && e.airDate && <span className="muted" style={{ fontSize: 12 }}>{date(e.airDate, { day: "numeric", month: "short", year: "numeric" })}</span>}
              </div>
            </div>
          );
        })}
      </div>

      <SeriesResults data={data} requests={requests} filters={filters} />
    </div>
  );
}

interface Req {
  key: string;
  label: string;
  season: number;
  episode: number | null;
}

function SeriesResults({ data, requests, filters }: { data: DetailsResponse; requests: Req[]; filters: Filters }) {
  const [results, setResults] = useState<Record<string, { loading: boolean; error?: string; list?: ReleaseView[]; done?: number; total?: number }>>({});
  const stream = useReleaseStream();
  const [running, setRunning] = useState(false);
  const { busy, enqueue } = useEnqueue(data);

  const searchAll = async () => {
    if (!requests.length) return;
    if (requests.length > 40 && !(await confirmDialog({ title: "Beaucoup de recherches", message: `${requests.length} recherches vont être lancées sur vos indexeurs. Un pack de saison est souvent plus efficace. Continuer ?` }))) return;
    setRunning(true);
    setResults(Object.fromEntries(requests.map((r) => [r.key, { loading: true }])));
    const queue = [...requests];
    const worker = async () => {
      while (queue.length) {
        const r = queue.shift()!;
        try {
          const res = await stream({ tmdbId: data.details.summary.tmdbId, mediaType: "tv", season: r.season, episode: r.episode, customQuery: null }, (b) =>
            setResults((p) => ({ ...p, [r.key]: { ...p[r.key], loading: true, done: b.done, total: b.total, list: mergeReleases(p[r.key]?.list, b.releases) } })),
          );
          setResults((p) => ({ ...p, [r.key]: { loading: false, list: res.releases } }));
        } catch (e) {
          setResults((p) => ({ ...p, [r.key]: { loading: false, error: errorMessage(e) } }));
        }
      }
    };
    // each search already queries indexers in parallel: two at a time is enough
    await Promise.all([worker(), worker()]);
    setRunning(false);
  };

  const downloadBest = async () => {
    let n = 0;
    for (const r of requests) {
      const best = applyFilters(results[r.key]?.list ?? [], filters)[0];
      if (best && (await enqueue(best, r.season, r.episode))) n++;
    }
    toast({ kind: n ? "success" : "warning", title: `${n} téléchargement(s) ajouté(s)`, message: n < requests.length ? `${requests.length - n} sans source correspondant aux filtres.` : undefined });
  };

  if (!requests.length) return <div className="hint">Sélectionnez des épisodes ou un pack de saison, puis lancez la recherche.</div>;
  const done = Object.keys(results).length > 0 && !running;
  return (
    <div className="col gap-14">
      <div className="row">
        <Button variant="primary" icon={<I.IconSearch size={15} />} onClick={searchAll} loading={running}>Rechercher {requests.length} élément(s)</Button>
        {done && <Button icon={<I.IconMagic size={15} />} onClick={downloadBest}>Télécharger la meilleure source pour chacun</Button>}
      </div>
      {requests.map((r) => {
        const st = results[r.key];
        if (!st) return null;
        const list = st.list ? applyFilters(st.list, filters) : [];
        return (
          <div key={r.key}>
            <div className="row" style={{ marginBottom: 8 }}>
              <b>{r.label}</b>
              {st.loading && <><Spinner size={14} />{st.total ? <span className="muted" style={{ fontSize: 12 }}>{st.done}/{st.total}</span> : null}</>}
              {st.list && <span className="muted" style={{ fontSize: 12 }}>{list.length} / {st.list.length} source(s)</span>}
            </div>
            {st.error && <Callout tone="err">{st.error}</Callout>}
            {st.list && (list.length ? (
              <div className="list">{list.slice(0, 8).map((x) => <ReleaseRow key={x.id} r={x} busy={busy === x.id} onPick={() => enqueue(x, r.season, r.episode)} originalLanguage={data.details.summary.originalLanguage} />)}</div>
            ) : <div className="card muted" style={{ padding: 12 }}>Aucune source correspondant aux filtres.</div>)}
          </div>
        );
      })}
    </div>
  );
}

/* ------------------------------------------------------------------ files panel */

function FilesPanel({ data, onChanged }: { data: DetailsResponse; onChanged: () => void }) {
  const s = data.details.summary;
  const files = useAsync(() => api.library.filesFor(s.mediaType, s.tmdbId), []);
  const missing = useAsync(() => (s.mediaType === "tv" && data.local.fileCount > 0 ? api.library.missingEpisodes(s.tmdbId) : Promise.resolve([])), []);
  const [subFor, setSubFor] = useState<MediaFile | null>(null);
  const [probing, setProbing] = useState<number | null>(null);

  const probe = async (f: MediaFile) => {
    setProbing(f.id);
    try {
      const nf = await api.library.probe(f.id);
      files.setData((files.data ?? []).map((x) => (x.id === nf.id ? nf : x)));
    } catch (e) {
      toastError("Analyse impossible", e);
    } finally {
      setProbing(null);
    }
  };
  const trash = async (f: MediaFile) => {
    if (!(await confirmDialog({ title: "Mettre à la corbeille ?", message: `${f.path}\n\nLe fichier sera placé dans la corbeille de Windows (récupérable).`, confirmLabel: "Mettre à la corbeille", danger: true }))) return;
    try {
      await api.library.trash(f.id);
      files.reload(true);
      onChanged();
    } catch (e) {
      toastError("Suppression impossible", e);
    }
  };

  if (files.loading) return <Skeleton h={120} />;
  if (files.error) return <ErrorState message={files.error} onRetry={() => files.reload()} />;
  if (!files.data?.length) return <Empty title="Aucun fichier">Ce titre n'est pas encore dans vos dossiers. Lancez un téléchargement ou ajoutez un emplacement de bibliothèque.</Empty>;

  return (
    <div className="col gap-14">
      {missing.data && missing.data.length > 0 && (
        <Callout tone="warn">
          {missing.data.length} épisode(s) diffusé(s) absent(s) du disque : {missing.data.slice(0, 12).map((m) => epCode(m.season, m.episode)).join(", ")}{missing.data.length > 12 ? "…" : ""}
        </Callout>
      )}
      <div className="list">
        {files.data.map((f) => {
          const declared: string[] = JSON.parse(f.releaseLangs || "[]");
          const audio: string[] = JSON.parse(f.audioLangs || "[]");
          const subs: string[] = JSON.parse(f.subLangs || "[]");
          const ext: string[] = JSON.parse(f.externalSubs || "[]");
          return (
            <div key={f.id} className="list-row" style={{ alignItems: "flex-start" }}>
              <div className="grow col gap-6">
                <div className="row gap-6">
                  {(f.season != null || f.episode != null) && <Badge tone="accent">{epCode(f.season, f.episode)}</Badge>}
                  {f.missing && <Badge tone="err">Introuvable</Badge>}
                  <span className="mono truncate selectable" title={f.path}>{f.path}</span>
                </div>
                <div className="row wrap gap-6">
                  <Badge>{bytes(f.size)}</Badge>
                  {f.resolution && <Badge>{f.resolution}</Badge>}
                  {f.probed ? (
                    <>
                      {f.videoCodec && <Badge tone="ok">{f.videoCodec} {f.width}×{f.height}</Badge>}
                      {audio.map((a) => <Badge key={`a${a}`} tone="ok" title="Piste audio vérifiée">Audio {langName(a)}</Badge>)}
                      {subs.map((a) => <Badge key={`s${a}`} tone="ok" title="Sous-titre intégré vérifié">ST {langName(a)}</Badge>)}
                    </>
                  ) : (
                    declared.map((l) => <Badge key={l} tone="outline" title="Déclarée dans le nom — analysez pour vérifier">{l} (non vérifié)</Badge>)
                  )}
                  {ext.map((p) => <Badge key={p} title={p}>ST externe {p.split(".").slice(-2, -1)[0]?.toUpperCase()}</Badge>)}
                </div>
              </div>
              <div className="row gap-4">
                <Button size="sm" variant="ghost" iconOnly icon={<I.IconPlay size={15} />} title="Lire" onClick={() => api.fs.open(f.path).catch((e) => toastError("Lecture", e))} />
                <Button size="sm" variant="ghost" iconOnly icon={<I.IconFolder size={15} />} title="Ouvrir le dossier" onClick={() => api.fs.reveal(f.path).catch((e) => toastError("Dossier", e))} />
                <Button size="sm" variant="ghost" iconOnly icon={<I.IconActivity size={15} />} title="Analyser (ffprobe)" loading={probing === f.id} onClick={() => probe(f)} />
                <Button size="sm" variant="ghost" iconOnly icon={<I.IconSubtitles size={15} />} title="Sous-titres" onClick={() => setSubFor(f)} />
                <Button size="sm" variant="ghost" iconOnly icon={<I.IconTrash size={15} />} title="Mettre à la corbeille" onClick={() => trash(f)} />
              </div>
            </div>
          );
        })}
      </div>
      <SubtitleModal file={subFor} onClose={() => setSubFor(null)} onDone={() => files.reload(true)} />
    </div>
  );
}

