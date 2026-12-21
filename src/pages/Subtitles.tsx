import { useMemo, useState } from "react";
import { api } from "../lib/api";
import { img, langName } from "../lib/format";
import { useAsync } from "../lib/hooks";
import { useApp } from "../stores/app";
import { Badge, Button, Callout, Empty, ErrorState, Page, Segmented, Skeleton } from "../components/ui";
import { SubtitleModal } from "../components/SubtitleModal";
import type { MediaFile } from "../bindings/MediaFile";

export default function Subtitles() {
  const [only, setOnly] = useState<"missing" | "all">("missing");
  const { data, error, loading, reload } = useAsync(() => api.subtitles.overview(only === "missing"), [only]);
  const integ = useAsync(() => api.integrations.list(), []);
  const prefs = useApp((s) => s.settings?.subtitles.languages ?? []);
  const go = useApp((s) => s.go);
  const [file, setFile] = useState<MediaFile | null>(null);
  const [q, setQ] = useState("");
  const os = integ.data?.find((i) => i.id === "opensubtitles");
  const rows = useMemo(() => (data ?? []).filter((r) => !q || r.title.toLowerCase().includes(q.toLowerCase())), [data, q]);

  return (
    <Page
      title="Sous-titres"
      sub={`Langues souhaitées : ${prefs.map(langName).join(", ") || "aucune"} — fichiers SRT, ASS et pistes intégrées`}
      actions={<Segmented id="subs" value={only} onChange={setOnly} options={[{ value: "missing", label: "Manquants" }, { value: "all", label: "Tous" }]} />}
    >
      {os && !os.enabled && (
        <div style={{ marginBottom: 16 }}>
          <Callout tone="warn">
            OpenSubtitles n'est pas configuré : l'inventaire fonctionne, mais pas la recherche.{" "}
            <a href="#" onClick={(e) => { e.preventDefault(); go("settings", { tab: "integrations" }); }}>Configurer</a>
          </Callout>
        </div>
      )}
      <div className="hint" style={{ marginBottom: 14 }}>
        Les pistes intégrées ne sont connues qu'après analyse du fichier (bouton « Analyser » de l'onglet Fichiers, ffprobe requis). Sans analyse, seuls les fichiers de sous-titres externes sont comptés.
      </div>
      <input className="input" style={{ width: 300, marginBottom: 14 }} placeholder="Filtrer…" value={q} onChange={(e) => setQ(e.target.value)} />
      {error && <ErrorState message={error} onRetry={() => reload()} />}
      {loading && <Skeleton h={200} r={14} />}
      {data && !rows.length && <Empty title={only === "missing" ? "Aucun sous-titre manquant" : "Aucun fichier"}>{only === "missing" ? "Tous vos fichiers ont des sous-titres dans les langues souhaitées." : "Ajoutez des fichiers à la bibliothèque."}</Empty>}
      {rows.length > 0 && (
        <div className="list">
          {rows.slice(0, 400).map((r) => (
            <div key={r.file.id} className="list-row">
              <div className="dl-thumb" style={{ width: 32 }}>{r.posterPath && <img src={img(r.posterPath, "w92")!} alt="" />}</div>
              <div className="grow">
                <div style={{ fontWeight: 600 }} className="truncate">{r.title}</div>
                <div className="mono muted truncate" style={{ fontSize: 11.5 }}>{r.file.path}</div>
              </div>
              <div className="row gap-4 wrap" style={{ justifyContent: "flex-end", maxWidth: 360 }}>
                {r.external.map((l, i) => <Badge key={`e${i}`} tone="ok">{l.toUpperCase()} · fichier</Badge>)}
                {r.embedded.map((l, i) => <Badge key={`i${i}`} tone="ok">{l.toUpperCase()} · intégré</Badge>)}
                {r.missing.map((l) => <Badge key={`m${l}`} tone="warn">{l.toUpperCase()} manquant</Badge>)}
              </div>
              <Button size="sm" onClick={() => setFile(r.file)} disabled={!os?.enabled}>Rechercher</Button>
            </div>
          ))}
        </div>
      )}
      <SubtitleModal file={file} onClose={() => setFile(null)} onDone={() => reload(true)} />
    </Page>
  );
}
