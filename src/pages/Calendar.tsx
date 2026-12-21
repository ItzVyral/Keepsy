import { useMemo, useState } from "react";
import { api } from "../lib/api";
import { img } from "../lib/format";
import { useAsync } from "../lib/hooks";
import { useApp } from "../stores/app";
import { Badge, Empty, ErrorState, Page, Segmented, Skeleton } from "../components/ui";

export default function Calendar() {
  const [days, setDays] = useState<"14" | "30" | "60">("30");
  const { data, error, loading, reload } = useAsync(() => api.automations.calendar(Number(days)), [days]);
  const openDetail = useApp((s) => s.openDetail);
  const groups = useMemo(() => {
    const m = new Map<string, NonNullable<typeof data>>();
    for (const e of data ?? []) m.set(e.date, [...(m.get(e.date) ?? []), e]);
    return [...m.entries()];
  }, [data]);
  const today = new Date().toISOString().slice(0, 10);

  return (
    <Page title="Calendrier" sub="Prochains épisodes des séries de votre bibliothèque et de vos favoris (TMDB), et du calendrier Sonarr" actions={<Segmented id="cal" value={days} onChange={setDays} options={[{ value: "14", label: "14 j" }, { value: "30", label: "30 j" }, { value: "60", label: "60 j" }]} />}>
      {error && <ErrorState message={error} onRetry={() => reload()} />}
      {loading && <Skeleton h={300} r={14} />}
      {data && !data.length && <Empty title="Rien de prévu">Ajoutez des séries en favoris ou à votre bibliothèque pour suivre leurs prochains épisodes.</Empty>}
      <div className="col gap-20">
        {groups.map(([d, items]) => (
          <section key={d} className="row" style={{ alignItems: "flex-start", gap: 24 }}>
            <div style={{ width: 90, flex: "none", position: "sticky", top: 0 }}>
              <div style={{ fontFamily: "var(--font-display)", fontWeight: 800, fontSize: 34, lineHeight: 1, color: d === today ? "var(--accent)" : undefined }}>{new Date(d).getDate()}</div>
              <div className="muted" style={{ textTransform: "capitalize" }}>{new Date(d).toLocaleDateString("fr-FR", { weekday: "long" })}</div>
              <div className="muted" style={{ fontSize: 12 }}>{new Date(d).toLocaleDateString("fr-FR", { month: "long" })}</div>
            </div>
            <div className="list grow">
              {items.map((e, i) => (
                <button key={i} className="list-row clickable" style={{ textAlign: "left" }} onClick={() => e.tmdbId && openDetail({ mediaType: "tv", tmdbId: e.tmdbId, tab: "download", season: e.season ?? undefined, episode: e.episode ?? undefined })}>
                  <div className="dl-thumb" style={{ width: 36 }}>{e.posterPath && <img src={img(e.posterPath, "w92")!} alt="" />}</div>
                  <div className="grow">
                    <b>{e.title}</b>
                    <div className="muted truncate" style={{ fontSize: 12.5 }}>{e.subtitle}</div>
                  </div>
                  {e.hasFile && <Badge tone="ok">Disponible</Badge>}
                  <Badge tone="outline">{e.source === "sonarr" ? "Sonarr" : "TMDB"}</Badge>
                </button>
              ))}
            </div>
          </section>
        ))}
      </div>
    </Page>
  );
}
