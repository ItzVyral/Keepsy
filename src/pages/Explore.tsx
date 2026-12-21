import { api } from "../lib/api";
import { useAsync } from "../lib/hooks";
import { useApp } from "../stores/app";
import { Badge, ErrorState, Page, Poster, PosterRow, SectionHead, Skeleton } from "../components/ui";

export default function Explore() {
  const { data, error, loading, reload } = useAsync(() => api.media.explore(), []);
  const openDetail = useApp((s) => s.openDetail);
  return (
    <Page title="Explorer" sub="Tendances, sorties et catalogue TMDB">
      {error && <ErrorState message={error} onRetry={() => reload()} />}
      {loading && !data && (
        <div className="col gap-20">
          {[0, 1, 2].map((i) => (
            <div key={i} className="row gap-14">{[0, 1, 2, 3, 4, 5, 6].map((j) => <Skeleton key={j} w={148} h={222} r={12} />)}</div>
          ))}
        </div>
      )}
      {data?.map((s) => (
        <section key={s.id} style={{ marginBottom: 36 }}>
          <SectionHead title={s.title} />
          <PosterRow>
            {s.items.map((m) => (
              <Poster
                key={`${m.mediaType}-${m.tmdbId}`}
                item={m}
                badge={m.isAnime ? <Badge>Animé</Badge> : m.mediaType === "tv" ? <Badge>Série</Badge> : null}
                onClick={() => openDetail({ mediaType: m.mediaType as "movie", tmdbId: m.tmdbId })}
              />
            ))}
          </PosterRow>
        </section>
      ))}
    </Page>
  );
}
