import { useState } from "react";
import { api } from "../lib/api";
import { bytes, date, img, relTime, STATUS_LABEL } from "../lib/format";
import { useAsync, useEvent } from "../lib/hooks";
import { useApp } from "../stores/app";
import { AccentArea } from "../components/Chart";
import { Badge, Button, Empty, ErrorState, Poster, PosterRow, Progress, SectionHead, Segmented, Skeleton, StatTile } from "../components/ui";
import * as I from "../components/icons";
import type { Dashboard as D } from "../bindings/Dashboard";

type Metric = "downloads" | "volume" | "library";

export default function Dashboard() {
  const [range, setRange] = useState<"7" | "30">("30");
  const [metric, setMetric] = useState<Metric>("downloads");
  const { data, error, loading, reload } = useAsync(() => api.stats.dashboard(Number(range)), [range]);
  const upcoming = useAsync(() => api.automations.calendar(14), []);
  const go = useApp((s) => s.go);
  const openDetail = useApp((s) => s.openDetail);
  useEvent("keepsy://downloads", () => reload(true));
  useEvent("keepsy://library-changed", () => reload(true));

  if (error) return <div className="page"><ErrorState message={error} onRetry={() => reload()} /></div>;
  if (loading && !data) return <DashSkeleton />;
  const d = data as D;
  const c = d.counters;
  const titles = c.movies + c.series + c.anime;
  const usedDisk = d.disks.reduce((a, x) => a + (x.total - x.available), 0);
  const freeDisk = d.disks.reduce((a, x) => a + x.available, 0);

  const points = d.days.map((p, i) => ({
    label: i === d.days.length - 1 ? "Aujourd'hui" : date(p.day, { day: "numeric", month: "short" }),
    value: metric === "downloads" ? p.downloads : metric === "volume" ? p.volume : p.libraryTotal,
  }));
  const fmt = metric === "volume" ? (n: number) => bytes(n, 0) : (n: number) => n.toLocaleString("fr-FR");

  return (
    <div className="page">
      {/* hero */}
      <section style={{ marginTop: 18 }}>
        <div className="hero-number tnum">{titles.toLocaleString("fr-FR")}</div>
        <div className="hero-label">
          {titles <= 1 ? "titre dans votre bibliothèque" : "titres dans votre bibliothèque"}
          {c.activeDownloads > 0 && <span className="muted"> · {c.activeDownloads} en téléchargement</span>}
        </div>
        {titles === 0 && (
          <div className="row" style={{ marginTop: 18 }}>
            <Button variant="primary" icon={<I.IconFolderAdd size={16} />} onClick={() => go("library")}>Ajouter un dossier</Button>
            <Button icon={<I.IconExplore size={16} />} onClick={() => go("explore")}>Explorer le catalogue</Button>
          </div>
        )}
      </section>

      <div className="divider" />

      {/* chart */}
      <section>
        <div className="section-head">
          <div className="grow">
            <h2>{range === "7" ? "Les 7 derniers jours" : "Les 30 derniers jours"}</h2>
            <div className="sub row gap-14" style={{ marginTop: 6 }}>
              <Segmented
                id="metric"
                value={metric}
                onChange={setMetric}
                options={[
                  { value: "downloads", label: "Téléchargements" },
                  { value: "volume", label: "Volume" },
                  { value: "library", label: "Bibliothèque" },
                ]}
              />
            </div>
          </div>
          <Segmented id="range" value={range} onChange={setRange} options={[{ value: "7", label: "7 j" }, { value: "30", label: "30 j" }]} />
          <Button size="sm" onClick={() => go("stats")}>Toutes les stats</Button>
        </div>
        <AccentArea data={points} format={fmt} id="dash" />
      </section>

      {/* counters strip */}
      <div className="stats-strip" style={{ marginTop: 18 }}>
        <StatTile label="Films" value={c.movies} sub={`${c.anime} animés`} />
        <StatTile label="Séries" value={c.series} sub={`${c.episodes.toLocaleString("fr-FR")} épisodes`} />
        <StatTile label="Téléchargements actifs" value={c.activeDownloads} sub={c.currentSpeed > 0 ? `${bytes(c.currentSpeed)}/s` : `${c.queuedDownloads} en file`} />
        <StatTile label="Terminés" value={c.completedDownloads} sub={c.failedDownloads ? `${c.failedDownloads} en erreur` : "aucune erreur"} />
      </div>
      <div className="stats-strip" style={{ borderTop: 0 }}>
        <StatTile label="Taille de la bibliothèque" value={bytes(c.librarySize)} sub={`${c.libraryFiles.toLocaleString("fr-FR")} fichiers`} />
        <StatTile label="Espace disque utilisé" value={bytes(usedDisk)} sub={`${d.disks.length} disque(s)`} />
        <StatTile label="Espace disponible" value={bytes(freeDisk)} sub={d.disks.map((x) => x.mountPoint).join("  ")} />
        <StatTile label="À vérifier" value={c.unmatchedFiles + c.missingFiles} sub={`${c.unmatchedFiles} non identifiés · ${c.missingFiles} manquants`} />
      </div>

      {/* recent media */}
      <section style={{ marginTop: 40 }}>
        <SectionHead title="Derniers ajouts" sub="Dans votre bibliothèque" actions={<Button size="sm" variant="ghost" onClick={() => go("library")}>Tout voir</Button>} />
        {d.recentMedia.length ? (
          <PosterRow>
            {d.recentMedia.map((m) => (
              <Poster key={m.id} item={m} favorite={m.favorite} onClick={() => openDetail({ mediaType: m.mediaType as "movie", tmdbId: m.tmdbId })} />
            ))}
          </PosterRow>
        ) : (
          <div className="card"><span className="muted">Ajoutez un dossier de films ou de séries pour remplir votre bibliothèque.</span></div>
        )}
      </section>

      <div className="grid-2" style={{ marginTop: 40, alignItems: "start" }}>
        {/* recent downloads */}
        <section>
          <SectionHead title="Téléchargements récents" actions={<Button size="sm" variant="ghost" onClick={() => go("downloads")}>Gérer</Button>} />
          {d.recentDownloads.length ? (
            <div className="list">
              {d.recentDownloads.map((x) => (
                <div className="list-row" key={x.id}>
                  <div className="dl-thumb" style={{ width: 34 }}>{x.posterPath && <img src={img(x.posterPath, "w92")!} alt="" />}</div>
                  <div className="grow">
                    <div className="truncate" style={{ fontWeight: 600 }}>{x.title}</div>
                    <div className="row" style={{ marginTop: 6 }}>
                      <div className="grow"><Progress value={x.progress} /></div>
                      <span className="muted tnum" style={{ fontSize: 12 }}>{Math.round(x.progress * 100)} %</span>
                    </div>
                  </div>
                  <Badge tone={x.status === "completed" ? "ok" : x.status === "error" ? "err" : x.status === "downloading" ? "accent" : undefined}>{STATUS_LABEL[x.status] ?? x.status}</Badge>
                </div>
              ))}
            </div>
          ) : (
            <div className="card muted">Aucun téléchargement pour l'instant.</div>
          )}
        </section>

        {/* upcoming */}
        <section>
          <SectionHead title="Prochains épisodes" sub="14 prochains jours" actions={<Button size="sm" variant="ghost" onClick={() => go("calendar")}>Calendrier</Button>} />
          {upcoming.data?.length ? (
            <div className="list">
              {upcoming.data.slice(0, 6).map((e, i) => (
                <button className="list-row clickable" key={i} onClick={() => e.tmdbId && openDetail({ mediaType: "tv", tmdbId: e.tmdbId })} style={{ textAlign: "left" }}>
                  <div style={{ width: 52, textAlign: "center" }}>
                    <div style={{ fontFamily: "var(--font-display)", fontWeight: 800, fontSize: 20 }}>{new Date(e.date).getDate()}</div>
                    <div className="muted" style={{ fontSize: 11, textTransform: "uppercase" }}>{new Date(e.date).toLocaleDateString("fr-FR", { month: "short" })}</div>
                  </div>
                  <div className="grow">
                    <div style={{ fontWeight: 600 }} className="truncate">{e.title}</div>
                    <div className="muted truncate" style={{ fontSize: 12.5 }}>{e.subtitle}</div>
                  </div>
                </button>
              ))}
            </div>
          ) : (
            <div className="card muted">{upcoming.loading ? "Chargement…" : "Aucun épisode prévu pour les séries de votre bibliothèque ou de vos favoris."}</div>
          )}
        </section>
      </div>

      <div className="grid-2" style={{ marginTop: 40, alignItems: "start" }}>
        <section>
          <SectionHead title="Les plus consultés" sub="30 derniers jours" />
          {d.mostViewed.length ? (
            <PosterRow>
              {d.mostViewed.map((m, i) => (
                <Poster key={m.id} rank={i + 1} item={m} onClick={() => openDetail({ mediaType: m.mediaType as "movie", tmdbId: m.tmdbId })} />
              ))}
            </PosterRow>
          ) : (
            <div className="card muted">Ouvrez des fiches de films ou de séries : les plus consultées apparaîtront ici.</div>
          )}
        </section>
        <section>
          <SectionHead title="Activité récente" />
          {d.activity.length ? (
            <div className="list">
              {d.activity.slice(0, 8).map((a) => (
                <div className="list-row" key={a.id}>
                  <span className="dot" style={{ color: a.kind.includes("error") ? "var(--err)" : a.kind === "download_done" ? "var(--ok)" : "var(--accent)" }} />
                  <span className="grow truncate">{a.message}</span>
                  <span className="muted nowrap" style={{ fontSize: 12 }}>{relTime(a.ts)}</span>
                </div>
              ))}
            </div>
          ) : (
            <Empty title="Rien à signaler">L'activité de Keepsy (ajouts, téléchargements, sous-titres) s'affichera ici.</Empty>
          )}
        </section>
      </div>
    </div>
  );
}

function DashSkeleton() {
  return (
    <div className="page">
      <Skeleton w={160} h={110} r={16} />
      <div style={{ height: 16 }} />
      <Skeleton w={260} h={18} />
      <div className="divider" />
      <Skeleton h={240} r={16} />
      <div style={{ height: 20 }} />
      <div className="grid-4">{[0, 1, 2, 3].map((i) => <Skeleton key={i} h={70} r={12} />)}</div>
    </div>
  );
}
