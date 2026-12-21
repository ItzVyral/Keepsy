import { AnimatePresence, motion } from "framer-motion";
import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { api, errorMessage } from "../lib/api";
import { useApp } from "../stores/app";
import { Button, Callout, Field, Logo, ease } from "./ui";
import * as I from "./icons";

/** First-run wizard: TMDB key, library folders, optional download stack. */
export function Onboarding() {
  const save = useApp((s) => s.saveSettings);
  const [step, setStep] = useState(0);
  const [tmdb, setTmdb] = useState("");
  const [tmdbState, setTmdbState] = useState<{ ok: boolean; msg: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [folders, setFolders] = useState<{ path: string; kind: string }[]>([]);

  const finish = () => save((s) => ({ ...s, general: { ...s.general, onboardingDone: true } }));

  const testTmdb = async () => {
    setBusy(true);
    try {
      await api.integrations.save({ id: "tmdb", enabled: true, url: "", username: "", extra: null, secret: tmdb.trim(), password: null });
      const r = await api.integrations.test("tmdb");
      setTmdbState({ ok: r.ok, msg: r.message });
      if (r.ok) setTimeout(() => setStep(2), 600);
    } catch (e) {
      setTmdbState({ ok: false, msg: errorMessage(e) });
    } finally {
      setBusy(false);
    }
  };

  const addFolder = async (kind: string) => {
    const p = await open({ directory: true, multiple: false, title: "Choisir un dossier" });
    if (typeof p !== "string") return;
    try {
      await api.library.addRoot(p, kind);
      setFolders((f) => [...f, { path: p, kind }]);
      if (kind === "movie") save((s) => ({ ...s, storage: { ...s.storage, moviesDir: s.storage.moviesDir || p } }));
      if (kind === "tv") save((s) => ({ ...s, storage: { ...s.storage, seriesDir: s.storage.seriesDir || p } }));
      if (kind === "anime") save((s) => ({ ...s, storage: { ...s.storage, animeDir: s.storage.animeDir || p } }));
    } catch (e) {
      useApp.getState().toast({ kind: "error", title: "Dossier refusé", message: errorMessage(e) });
    }
  };

  const steps = [
    <div key="0" className="col gap-20" style={{ alignItems: "center", textAlign: "center" }}>
      <Logo size={88} animated />
      <h1 style={{ fontSize: 36 }}>Bienvenue dans Keepsy</h1>
      <p style={{ color: "var(--text-2)", maxWidth: 460, lineHeight: 1.6 }}>
        Rechercher, organiser et télécharger vos films, séries et animés depuis un seul endroit. Trois étapes rapides pour commencer.
      </p>
      <Button variant="primary" size="lg" onClick={() => setStep(1)}>Commencer</Button>
    </div>,
    <div key="1" className="col gap-14">
      <div className="label">Étape 1 sur 3</div>
      <h2>Connecter TMDB</h2>
      <p style={{ color: "var(--text-2)", lineHeight: 1.6 }}>
        Keepsy utilise The Movie Database pour les affiches, synopsis, saisons et épisodes. La clé est gratuite : créez un compte sur themoviedb.org, puis Paramètres › API.
        Elle est stockée dans le coffre-fort de Windows, jamais en clair.
      </p>
      <Field label="Clé API v3 ou jeton d'accès v4">
        <input className="input" type="password" value={tmdb} onChange={(e) => setTmdb(e.target.value)} placeholder="Collez votre clé ici" autoFocus />
      </Field>
      {tmdbState && <Callout tone={tmdbState.ok ? "info" : "err"}>{tmdbState.msg}</Callout>}
      <div className="row">
        <Button variant="ghost" onClick={() => setStep(2)}>Plus tard</Button>
        <div className="spacer" />
        <Button variant="primary" onClick={testTmdb} loading={busy} disabled={tmdb.trim().length < 16}>Vérifier et continuer</Button>
      </div>
    </div>,
    <div key="2" className="col gap-14">
      <div className="label">Étape 2 sur 3</div>
      <h2>Vos dossiers</h2>
      <p style={{ color: "var(--text-2)", lineHeight: 1.6 }}>Indiquez où se trouvent vos médias. Keepsy les analysera et les identifiera automatiquement. Aucun fichier n'est modifié sans votre accord.</p>
      <div className="row wrap">
        <Button icon={<I.IconMovie size={16} />} onClick={() => addFolder("movie")}>Dossier de films</Button>
        <Button icon={<I.IconSeries size={16} />} onClick={() => addFolder("tv")}>Dossier de séries</Button>
        <Button icon={<I.IconAnime size={16} />} onClick={() => addFolder("anime")}>Dossier d'animés</Button>
      </div>
      {folders.map((f) => (
        <div key={f.path} className="row muted" style={{ fontSize: 13 }}>
          <I.IconTickCircle size={16} /> {f.path}
        </div>
      ))}
      <div className="row">
        <Button variant="ghost" onClick={() => setStep(1)}>Retour</Button>
        <div className="spacer" />
        <Button variant="primary" onClick={() => setStep(3)}>{folders.length ? "Continuer" : "Passer"}</Button>
      </div>
    </div>,
    <div key="3" className="col gap-14">
      <div className="label">Étape 3 sur 3</div>
      <h2>Téléchargements (facultatif)</h2>
      <p style={{ color: "var(--text-2)", lineHeight: 1.6 }}>
        Pour télécharger, Keepsy s'appuie sur <b>Prowlarr</b> (vos indexeurs) et <b>qBittorrent</b> (le client). Vous pouvez les connecter maintenant ou plus tard dans
        Paramètres › Intégrations. Toutes les fonctions locales (bibliothèque, sous-titres, statistiques) fonctionnent sans eux.
      </p>
      <div className="row">
        <Button variant="ghost" onClick={() => setStep(2)}>Retour</Button>
        <div className="spacer" />
        <Button
          onClick={() => {
            finish();
            useApp.getState().go("settings", { tab: "integrations" });
          }}
        >
          Configurer maintenant
        </Button>
        <Button variant="primary" onClick={finish}>Terminer</Button>
      </div>
    </div>,
  ];

  return (
    <motion.div className="modal-backdrop" style={{ zIndex: 300, backdropFilter: "blur(24px)" }} initial={{ opacity: 0 }} animate={{ opacity: 1 }}>
      <div className="modal" style={{ width: "min(620px, 100%)", padding: 32, overflow: "hidden" }}>
        <AnimatePresence mode="wait">
          <motion.div key={step} initial={{ opacity: 0, x: 24 }} animate={{ opacity: 1, x: 0 }} exit={{ opacity: 0, x: -24 }} transition={{ duration: 0.28, ease }}>
            {steps[step]}
          </motion.div>
        </AnimatePresence>
      </div>
    </motion.div>
  );
}
