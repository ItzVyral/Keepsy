import { api } from "../lib/api";
import { relTime } from "../lib/format";
import { useAsync } from "../lib/hooks";
import { confirmDialog, toastError, useApp } from "../stores/app";
import { Button, Empty, ErrorState, Page, Poster, Skeleton } from "../components/ui";
import * as I from "../components/icons";

export function Favorites() {
  const { data, error, loading, reload } = useAsync(() => api.media.favorites(), []);
  const openDetail = useApp((s) => s.openDetail);
  const go = useApp((s) => s.go);
  return (
    <Page title="Favoris" sub="Les titres que vous gardez à l'œil — leurs prochains épisodes apparaissent dans le calendrier">
      {error && <ErrorState message={error} onRetry={() => reload()} />}
      {loading && <div className="poster-grid">{Array.from({ length: 8 }, (_, i) => <Skeleton key={i} h={240} r={12} />)}</div>}
      {data && !data.length && (
        <Empty title="Aucun favori" icon={<I.IconHeart size={64} />} action={<Button onClick={() => go("explore")}>Explorer le catalogue</Button>}>
          Ouvrez la fiche d'un film ou d'une série et cliquez sur « Ajouter aux favoris ».
        </Empty>
      )}
      <div className="poster-grid">
        {data?.map((m) => (
          <Poster key={m.id} item={m} favorite onClick={() => openDetail({ mediaType: m.mediaType as "movie", tmdbId: m.tmdbId })} />
        ))}
      </div>
    </Page>
  );
}

export function History() {
  const { data, error, loading, reload } = useAsync(() => api.media.history(200), []);
  const openDetail = useApp((s) => s.openDetail);
  const clear = async () => {
    if (!(await confirmDialog({ title: "Effacer l'historique ?", message: "Les consultations et le classement « les plus consultés » seront remis à zéro.", confirmLabel: "Effacer", danger: true }))) return;
    await api.media.clearHistory().catch((e) => toastError("Historique", e));
    reload();
  };
  return (
    <Page title="Historique" sub="Les fiches que vous avez consultées récemment" actions={data?.length ? <Button icon={<I.IconTrash size={15} />} onClick={clear}>Effacer</Button> : null}>
      {error && <ErrorState message={error} onRetry={() => reload()} />}
      {loading && <div className="poster-grid">{Array.from({ length: 8 }, (_, i) => <Skeleton key={i} h={240} r={12} />)}</div>}
      {data && !data.length && <Empty title="Historique vide">Les titres que vous consultez apparaîtront ici.</Empty>}
      <div className="poster-grid">
        {data?.map((m) => (
          <Poster key={m.id} item={m} favorite={m.favorite} sub={`${relTime(m.lastViewed)} · ${m.viewCount} vue(s)`} onClick={() => openDetail({ mediaType: m.mediaType as "movie", tmdbId: m.tmdbId })} />
        ))}
      </div>
    </Page>
  );
}
