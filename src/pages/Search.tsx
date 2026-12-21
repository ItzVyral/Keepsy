import { motion } from "framer-motion";
import { useEffect, useRef, useState } from "react";
import { api, errorMessage } from "../lib/api";
import { img, runtime } from "../lib/format";
import { useAsync, useDebounced } from "../lib/hooks";
import { useApp } from "../stores/app";
import { Badge, Callout, Empty, ErrorState, Page, Segmented, Skeleton, ease } from "../components/ui";
import * as I from "../components/icons";
import type { SearchFilters } from "../bindings/SearchFilters";
import type { SearchResponse } from "../bindings/SearchResponse";
import type { Suggestion } from "../bindings/Suggestion";

const KINDS = [
  { value: "all", label: "Tout" },
  { value: "movie", label: "Films" },
  { value: "tv", label: "Séries" },
  { value: "anime", label: "Animés" },
  { value: "animation", label: "Animation" },
  { value: "documentary", label: "Documentaires" },
];

const LANGS = [
  ["", "Toutes langues"], ["fr", "Français"], ["en", "Anglais"], ["ja", "Japonais"], ["ko", "Coréen"], ["es", "Espagnol"], ["it", "Italien"], ["de", "Allemand"], ["zh", "Chinois"],
];

export default function Search({ initial }: { initial?: string }) {
  const [q, setQ] = useState(initial ?? "");
  const [filters, setFilters] = useState<SearchFilters>({ kind: "all", yearFrom: null, yearTo: null, genreId: null, language: null, sort: "relevance", minRating: null });
  const [res, setRes] = useState<SearchResponse | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [sugg, setSugg] = useState<Suggestion[]>([]);
  const [showSugg, setShowSugg] = useState(false);
  const dq = useDebounced(q, 220);
  const genres = useAsync(() => api.media.genres(), []);
  const openDetail = useApp((s) => s.openDetail);
  const inputRef = useRef<HTMLInputElement>(null);

  const run = async (query = q, f = filters) => {
    if (!query.trim()) return;
    setShowSugg(false);
    setLoading(true);
    setError(null);
    try {
      setRes(await api.search.media(query, f));
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    inputRef.current?.focus();
    if (initial) run(initial);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (dq.trim().length < 2) return setSugg([]);
    let alive = true;
    api.search.suggest(dq).then((s) => alive && setSugg(s)).catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [dq]);

  const setF = (patch: Partial<SearchFilters>) => {
    const f = { ...filters, ...patch };
    setFilters(f);
    if (res) run(q, f);
  };

  return (
    <Page title="Recherche" sub="Films, séries, saisons, épisodes, animés, OAV et documentaires — essayez « Arcane S02 » ou « One Piece saison 3 épisode 12 »">
      <div style={{ position: "relative", marginBottom: 16 }}>
        <div className="input-icon">
          <I.IconSearch size={18} />
          <input
            ref={inputRef}
            className="input"
            style={{ height: 50, fontSize: 16, borderRadius: 14 }}
            value={q}
            placeholder="Rechercher un titre…"
            onChange={(e) => {
              setQ(e.target.value);
              setShowSugg(true);
            }}
            onKeyDown={(e) => e.key === "Enter" && run()}
            onBlur={() => setTimeout(() => setShowSugg(false), 150)}
            onFocus={() => setShowSugg(true)}
          />
        </div>
        {showSugg && sugg.length > 0 && (
          <motion.div className="menu" style={{ left: 0, right: 0, top: 56 }} initial={{ opacity: 0, y: -4 }} animate={{ opacity: 1, y: 0 }}>
            {sugg.slice(0, 8).map((s) => (
              <button key={`${s.item.mediaType}${s.item.tmdbId}`} onMouseDown={() => openDetail({ mediaType: s.item.mediaType as "movie", tmdbId: s.item.tmdbId })} style={{ height: 48 }}>
                {s.item.posterPath ? <img src={img(s.item.posterPath, "w92")!} alt="" style={{ width: 26, height: 39, borderRadius: 4, objectFit: "cover" }} /> : <span style={{ width: 26 }} />}
                <span className="grow truncate">{s.item.title}</span>
                <span className="muted">{s.item.year}</span>
                {s.source === "library" && <Badge tone="accent">Bibliothèque</Badge>}
              </button>
            ))}
          </motion.div>
        )}
      </div>

      <div className="row wrap" style={{ marginBottom: 22 }}>
        <Segmented id="kind" value={filters.kind || "all"} onChange={(v) => setF({ kind: v })} options={KINDS} />
        <select className="select" style={{ width: 170 }} value={filters.genreId ?? ""} onChange={(e) => setF({ genreId: e.target.value ? Number(e.target.value) : null })} aria-label="Genre">
          <option value="">Tous les genres</option>
          {genres.data?.map((g) => <option key={g.id} value={g.id}>{g.name}</option>)}
        </select>
        <select className="select" style={{ width: 150 }} value={filters.language ?? ""} onChange={(e) => setF({ language: e.target.value || null })} aria-label="Langue originale">
          {LANGS.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
        </select>
        <input className="input" style={{ width: 92 }} placeholder="De" inputMode="numeric" value={filters.yearFrom ?? ""} onChange={(e) => setF({ yearFrom: /^\d{4}$/.test(e.target.value) ? Number(e.target.value) : null })} aria-label="Année minimale" />
        <input className="input" style={{ width: 92 }} placeholder="À" inputMode="numeric" value={filters.yearTo ?? ""} onChange={(e) => setF({ yearTo: /^\d{4}$/.test(e.target.value) ? Number(e.target.value) : null })} aria-label="Année maximale" />
        <div className="spacer" />
        <select className="select" style={{ width: 170 }} value={filters.sort} onChange={(e) => setF({ sort: e.target.value })} aria-label="Tri">
          <option value="relevance">Pertinence</option>
          <option value="popularity">Popularité</option>
          <option value="date">Date de sortie</option>
          <option value="rating">Note</option>
        </select>
      </div>

      {error && <ErrorState message={error} onRetry={() => run()} />}
      {res?.correctedQuery && <div style={{ marginBottom: 14 }}><Callout>Aucun résultat exact pour « {res.query} » — résultats pour <b>{res.correctedQuery}</b>.</Callout></div>}
      {res?.episodeTarget && (
        <div style={{ marginBottom: 14 }}>
          <Callout>Recherche d'épisode : saison {res.episodeTarget.season}{res.episodeTarget.episode != null ? `, épisode ${res.episodeTarget.episode}` : ""}. Choisissez la série ci-dessous.</Callout>
        </div>
      )}
      {loading && <div className="col">{[0, 1, 2, 3].map((i) => <Skeleton key={i} h={150} r={14} />)}</div>}
      {!loading && res && !res.results.length && <Empty title="Aucun résultat">Essayez un autre titre, le titre original, ou retirez des filtres.</Empty>}
      {!loading && !res && !error && <Empty title="Que cherchez-vous ?">Tapez un titre puis Entrée. La recherche tolère les fautes de frappe et comprend « S02E05 ».</Empty>}

      <div className="col gap-14">
        {!loading &&
          res?.results.map((m, i) => (
            <motion.button
              key={`${m.mediaType}-${m.tmdbId}`}
              className="card"
              style={{ display: "flex", gap: 18, textAlign: "left", padding: 14 }}
              initial={{ opacity: 0, y: 8 }}
              animate={{ opacity: 1, y: 0 }}
              transition={{ duration: 0.3, delay: Math.min(i, 10) * 0.03, ease }}
              whileHover={{ backgroundColor: "rgba(255,255,255,0.06)" }}
              onClick={() => openDetail({ mediaType: m.mediaType as "movie", tmdbId: m.tmdbId, season: res.episodeTarget?.season, episode: res.episodeTarget?.episode ?? undefined, tab: res.episodeTarget ? "download" : undefined })}
            >
              <div style={{ width: 92, flex: "none", aspectRatio: "2/3", borderRadius: 10, overflow: "hidden", background: "var(--surface-2)" }}>
                {m.posterPath && <img src={img(m.posterPath, "w185")!} alt="" style={{ width: "100%", height: "100%", objectFit: "cover" }} loading="lazy" />}
              </div>
              <div className="grow">
                <div className="row wrap gap-6">
                  <span style={{ fontFamily: "var(--font-display)", fontWeight: 800, fontSize: 18 }}>{m.title}</span>
                  {m.year && <span className="muted">{m.year}</span>}
                </div>
                {m.originalTitle && m.originalTitle !== m.title && <div className="muted" style={{ fontSize: 12.5 }}>Titre original : {m.originalTitle}</div>}
                <div className="row wrap gap-6" style={{ marginTop: 8 }}>
                  <Badge tone="accent">{m.isAnime ? "Animé" : m.mediaType === "movie" ? "Film" : "Série"}</Badge>
                  {m.vote > 0 && <Badge><I.IconStar size={11} weight="Filled" /> {m.vote.toFixed(1)}</Badge>}
                  {runtime(m.runtime) && <Badge>{runtime(m.runtime)}{m.mediaType === "tv" ? " / ép." : ""}</Badge>}
                  {m.originalLanguage && <Badge title="Langue originale (TMDB)">VO : {m.originalLanguage.toUpperCase()}</Badge>}
                  {m.genres.slice(0, 4).map((g) => <Badge key={g} tone="outline">{g}</Badge>)}
                </div>
                <p className="clamp-2" style={{ color: "var(--text-2)", marginTop: 10, lineHeight: 1.55 }}>{m.overview || "Pas de synopsis disponible."}</p>
              </div>
            </motion.button>
          ))}
      </div>
    </Page>
  );
}
