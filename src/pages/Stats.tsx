import { useState } from "react";
import { api } from "../lib/api";
import { bytes, date } from "../lib/format";
import { useAsync } from "../lib/hooks";
import { AccentArea, AccentBars } from "../components/Chart";
import { ErrorState, Page, SectionHead, Segmented, Skeleton, StatTile } from "../components/ui";

export default function Stats() {
  const [days, setDays] = useState<"30" | "90" | "365">("90");
  const { data, error, loading, reload } = useAsync(() => api.stats.detailed(Number(days)), [days]);
  if (error) return <Page title="Statistiques"><ErrorState message={error} onRetry={() => reload()} /></Page>;
  const lbl = (d: string) => date(d, { day: "numeric", month: "short" });
  return (
    <Page title="Statistiques" sub="Calculées à partir de vos données locales" actions={<Segmented id="st" value={days} onChange={setDays} options={[{ value: "30", label: "30 j" }, { value: "90", label: "90 j" }, { value: "365", label: "1 an" }]} />}>
      {loading || !data ? (
        <Skeleton h={400} r={16} />
      ) : (
        <div className="col gap-20">
          <div className="stats-strip">
            <StatTile label="Volume téléchargé (total)" value={bytes(data.totalDownloaded)} />
            <StatTile label="Téléchargements sur la période" value={data.days.reduce((a, d) => a + d.downloads, 0)} />
            <StatTile label="Fichiers ajoutés sur la période" value={data.days.reduce((a, d) => a + d.added, 0)} />
            <StatTile label="Durée moyenne d'un téléchargement" value={data.avgDownloadMinutes != null ? `${Math.round(data.avgDownloadMinutes)} min` : "—"} />
          </div>
          <div className="grid-2">
            <div className="card"><SectionHead title="Téléchargements par jour" /><AccentArea id="s1" data={data.days.map((d) => ({ label: lbl(d.day), value: d.downloads }))} height={220} /></div>
            <div className="card"><SectionHead title="Volume par jour" /><AccentArea id="s2" data={data.days.map((d) => ({ label: lbl(d.day), value: d.volume }))} height={220} format={(n) => bytes(n, 0)} /></div>
          </div>
          <div className="card"><SectionHead title="Évolution de la bibliothèque" sub="Nombre de fichiers" /><AccentArea id="s3" data={data.days.map((d) => ({ label: lbl(d.day), value: d.libraryTotal }))} height={220} /></div>
          <div className="grid-2">
            <div className="card"><SectionHead title="Par résolution" /><AccentBars data={data.byResolution.map((b) => ({ label: b.label, value: b.value }))} /></div>
            <div className="card"><SectionHead title="Par décennie" /><AccentBars data={data.byDecade.map((b) => ({ label: b.label, value: b.value }))} /></div>
          </div>
          <div className="grid-2">
            <div className="card"><SectionHead title="Genres les plus présents" /><AccentBars data={data.byGenre.map((b) => ({ label: b.label.slice(0, 10), value: b.value }))} /></div>
            <div className="card"><SectionHead title="Indexeurs les plus utilisés" />{data.byIndexer.length ? <AccentBars data={data.byIndexer.map((b) => ({ label: b.label.slice(0, 12), value: b.value }))} /> : <div className="muted">Pas encore de téléchargement terminé.</div>}</div>
          </div>
        </div>
      )}
    </Page>
  );
}
