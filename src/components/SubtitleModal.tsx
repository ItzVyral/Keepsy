import { useEffect, useState } from "react";
import { api, errorMessage } from "../lib/api";
import { langName } from "../lib/format";
import { toast, toastError, useApp } from "../stores/app";
import { Badge, Button, Empty, ErrorState, Modal, ModalHead, Spinner } from "./ui";
import type { MediaFile } from "../bindings/MediaFile";
import type { SubtitleResult } from "../bindings/SubtitleResult";

const ALL = ["fr", "en", "es", "de", "it", "pt", "ja"];

export function SubtitleModal({ file, onClose, onDone }: { file: MediaFile | null; onClose: () => void; onDone?: () => void }) {
  const prefs = useApp((s) => s.settings?.subtitles.languages ?? ["fr", "en"]);
  const [langs, setLangs] = useState<string[]>(prefs);
  const [res, setRes] = useState<SubtitleResult[] | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState<number | null>(null);

  const search = async () => {
    if (!file) return;
    setLoading(true);
    setErr(null);
    try {
      setRes(await api.subtitles.search(file.id, langs));
    } catch (e) {
      setErr(errorMessage(e));
    } finally {
      setLoading(false);
    }
  };
  useEffect(() => {
    if (file) {
      setRes(null);
      search();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [file?.id]);

  const get = async (s: SubtitleResult) => {
    if (!file) return;
    setBusy(s.fileId);
    try {
      const p = await api.subtitles.download(file.id, s.fileId, s.language);
      toast({ kind: "success", title: "Sous-titre ajouté", message: p });
      onDone?.();
    } catch (e) {
      toastError("Téléchargement du sous-titre", e);
    } finally {
      setBusy(null);
    }
  };

  return (
    <Modal open={!!file} onClose={onClose} wide label="Sous-titres">
      <ModalHead title="Sous-titres" sub={file?.path} onClose={onClose} />
      <div className="row wrap gap-6" style={{ marginBottom: 14 }}>
        {ALL.map((l) => (
          <button key={l} className="chip" aria-pressed={langs.includes(l)} onClick={() => setLangs((x) => (x.includes(l) ? x.filter((y) => y !== l) : [...x, l]))}>
            {langName(l)}
          </button>
        ))}
        <div className="spacer" />
        <Button onClick={search} loading={loading}>Rechercher</Button>
      </div>
      {err && <ErrorState message={err} onRetry={search} />}
      {loading && <div className="row" style={{ justifyContent: "center", padding: 24 }}><Spinner /></div>}
      {!loading && res && !res.length && <Empty title="Aucun sous-titre trouvé">Essayez d'autres langues.</Empty>}
      {!loading && res && res.length > 0 && (
        <div className="list" style={{ maxHeight: "55vh", overflowY: "auto" }}>
          {res.slice(0, 60).map((s) => (
            <div className="list-row" key={s.fileId}>
              <Badge tone="accent">{s.language.toUpperCase()}</Badge>
              <div className="grow">
                <div className="truncate mono">{s.release || s.fileName}</div>
                <div className="row gap-6 wrap" style={{ marginTop: 4 }}>
                  {s.hashMatch && <Badge tone="ok">Correspond exactement au fichier</Badge>}
                  {s.fromTrusted && <Badge>Source de confiance</Badge>}
                  {s.hearingImpaired && <Badge>Malentendants</Badge>}
                  {(s.machineTranslated || s.aiTranslated) && <Badge tone="warn">Traduction automatique</Badge>}
                  <span className="muted" style={{ fontSize: 12 }}>{s.downloadCount.toLocaleString("fr-FR")} téléchargements</span>
                </div>
              </div>
              <Button size="sm" variant="primary" loading={busy === s.fileId} onClick={() => get(s)}>Ajouter</Button>
            </div>
          ))}
        </div>
      )}
    </Modal>
  );
}
