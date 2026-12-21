import { motion } from "framer-motion";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useRef, useState } from "react";
import { api, errorMessage } from "../lib/api";
import { useEvent } from "../lib/hooks";
import { toast } from "../stores/app";
import { Button, Callout, Modal, ModalHead, Spinner } from "./ui";
import * as I from "./icons";
import type { SetupOutcome } from "../bindings/SetupOutcome";
import type { SetupProgress } from "../bindings/SetupProgress";

const NAMES: Record<string, string> = {
  qbittorrent: "qBittorrent", prowlarr: "Prowlarr", sonarr: "Sonarr", radarr: "Radarr", jellyfin: "Jellyfin", plex: "Plex", tmdb: "TMDB", opensubtitles: "OpenSubtitles",
};

/**
 * Guided automatic setup: detect → (ask) install with winget → start → read the
 * service's own config → fill in Keepsy → test. Asks before installing or restarting anything.
 */
export function SetupModal({ id, onClose, onDone }: { id: string | null; onClose: () => void; onDone: () => void }) {
  const [log, setLog] = useState<SetupProgress[]>([]);
  const [running, setRunning] = useState(false);
  const [result, setResult] = useState<SetupOutcome | null>(null);
  const started = useRef<string | null>(null);
  const name = id ? NAMES[id] ?? id : "";

  useEvent<SetupProgress>("keepsy://extension-setup", (p) => {
    if (p.id === id) setLog((l) => (l[l.length - 1]?.message === p.message ? l : [...l.slice(-40), p]));
  });

  const run = async (install: boolean, allowRestart: boolean) => {
    if (!id) return;
    setRunning(true);
    setResult(null);
    try {
      const r = await api.integrations.setup(id, install, allowRestart);
      setResult(r);
      if (r.status === "ok") {
        toast({ kind: "success", title: `${name} est prêt`, message: r.message });
        onDone();
      }
      if (r.status === "needs_user" && r.openUrl) openUrl(r.openUrl).catch(() => undefined);
    } catch (e) {
      setResult({ status: "error", message: errorMessage(e), openUrl: null });
    } finally {
      setRunning(false);
    }
  };

  useEffect(() => {
    if (id && started.current !== id) {
      started.current = id;
      setLog([]);
      setResult(null);
      run(false, false);
    }
    if (!id) started.current = null;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  return (
    <Modal open={!!id} onClose={() => !running && onClose()} label={`Configuration de ${name}`}>
      <ModalHead title={`Configuration automatique — ${name}`} sub="Keepsy vérifie cet appareil, installe si besoin, puis configure tout seul." onClose={() => !running && onClose()} />

      <div className="col gap-6" style={{ minHeight: 90, marginBottom: 14 }}>
        {log.map((l, i) => (
          <motion.div key={i} className="row gap-6" style={{ fontSize: 13, color: i === log.length - 1 && running ? "var(--text)" : "var(--text-3)" }} initial={{ opacity: 0, x: -6 }} animate={{ opacity: 1, x: 0 }}>
            {i === log.length - 1 && running ? <Spinner size={13} /> : <I.IconCheck size={13} />}
            <span className="truncate">{l.message}</span>
          </motion.div>
        ))}
        {running && !log.length && <div className="row gap-6 muted"><Spinner size={13} /> Recherche sur cet appareil…</div>}
      </div>

      {result?.status === "needs_install" && (
        <>
          <Callout tone="warn">
            <b>{name} n'est pas installé sur cet appareil.</b> Keepsy peut l'installer pour vous avec winget, le gestionnaire de paquets officiel de Windows, depuis la source officielle de l'éditeur.
            Windows peut afficher une demande d'autorisation. En continuant, vous acceptez la licence de {name}.
          </Callout>
          <div className="modal-foot">
            <Button onClick={onClose}>Annuler</Button>
            <Button variant="primary" icon={<I.IconDownload size={15} />} onClick={() => run(true, false)}>Installer et configurer</Button>
          </div>
        </>
      )}
      {result?.status === "needs_restart" && (
        <>
          <Callout tone="warn">{result.message}</Callout>
          <div className="modal-foot">
            <Button onClick={onClose}>Plus tard</Button>
            <Button variant="primary" onClick={() => run(false, true)}>Redémarrer qBittorrent et configurer</Button>
          </div>
        </>
      )}
      {result?.status === "needs_user" && (
        <>
          <Callout>{result.message}</Callout>
          <div className="modal-foot">
            {result.openUrl && <Button onClick={() => openUrl(result.openUrl!)}>Rouvrir la page</Button>}
            <Button variant="primary" onClick={() => run(false, false)}>J'ai terminé, réessayer</Button>
          </div>
        </>
      )}
      {result?.status === "error" && (
        <>
          <Callout tone="err">{result.message}</Callout>
          <div className="modal-foot">
            <Button onClick={onClose}>Fermer</Button>
            <Button variant="primary" onClick={() => run(false, false)}>Réessayer</Button>
          </div>
        </>
      )}
      {result?.status === "ok" && (
        <>
          <Callout>{result.message}</Callout>
          <div className="modal-foot"><Button variant="primary" onClick={onClose}>Terminé</Button></div>
        </>
      )}
    </Modal>
  );
}
