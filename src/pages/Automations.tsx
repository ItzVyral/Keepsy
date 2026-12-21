import { api } from "../lib/api";
import { useAsync } from "../lib/hooks";
import { toast, toastError, useApp } from "../stores/app";
import { Button, Callout, Field, Page, Switch } from "../components/ui";
import type { AutomationSettings } from "../bindings/AutomationSettings";

function Row({ title, desc, children }: { title: string; desc: string; children: React.ReactNode }) {
  return (
    <div className="set-row">
      <div className="set-text">
        <div className="set-title">{title}</div>
        <div className="set-desc">{desc}</div>
      </div>
      {children}
    </div>
  );
}

export default function Automations() {
  const settings = useApp((s) => s.settings);
  const save = useApp((s) => s.saveSettings);
  const integ = useAsync(() => api.integrations.list(), []);
  if (!settings) return null;
  const a = settings.automations;
  const st = settings.storage;
  const set = (patch: Partial<AutomationSettings>) => save((s) => ({ ...s, automations: { ...s.automations, ...patch } }));
  const enabled = (id: string) => integ.data?.find((i) => i.id === id)?.enabled ?? false;

  return (
    <Page title="Automatisations" sub="Ce que Keepsy fait seul quand un téléchargement se termine, et en arrière-plan">
      <div className="col gap-20">
        <div className="card">
          <div className="card-title" style={{ marginBottom: 4 }}>Après chaque téléchargement</div>
          <Row title="Ranger dans la bibliothèque" desc={`Copie (ou lien physique si même disque, pour continuer le partage) vers ${[st.moviesDir, st.seriesDir, st.animeDir].filter(Boolean).join(", ") || "vos dossiers de bibliothèque (à définir dans Paramètres › Stockage)"}.`}>
            <Switch checked={a.moveCompleted} onChange={(v) => set({ moveCompleted: v })} />
          </Row>
          <Row title="Renommer selon les modèles" desc="Applique les modèles de nommage ci-dessous lors du rangement.">
            <Switch checked={a.rename} onChange={(v) => set({ rename: v })} disabled={!a.moveCompleted} />
          </Row>
          <Row title="Retirer du client après rangement" desc="Supprime le torrent de qBittorrent (sans supprimer les fichiers) et déplace au lieu de copier. Arrête le partage.">
            <Switch checked={a.removeFromClient} onChange={(v) => set({ removeFromClient: v })} disabled={!a.moveCompleted} />
          </Row>
          <Row title="Télécharger les sous-titres" desc={enabled("opensubtitles") ? "Récupère automatiquement les sous-titres manquants dans vos langues (OpenSubtitles)." : "Nécessite OpenSubtitles (Paramètres › Intégrations)."}>
            <Switch checked={a.fetchSubtitles} onChange={(v) => set({ fetchSubtitles: v })} disabled={!enabled("opensubtitles")} />
          </Row>
          <Row title="Actualiser Jellyfin" desc={enabled("jellyfin") ? "Lance une actualisation de la bibliothèque Jellyfin." : "Jellyfin n'est pas configuré."}>
            <Switch checked={a.refreshJellyfin} onChange={(v) => set({ refreshJellyfin: v })} disabled={!enabled("jellyfin")} />
          </Row>
          <Row title="Actualiser Plex" desc={enabled("plex") ? "Lance une actualisation de toutes les bibliothèques Plex." : "Plex n'est pas configuré."}>
            <Switch checked={a.refreshPlex} onChange={(v) => set({ refreshPlex: v })} disabled={!enabled("plex")} />
          </Row>
        </div>

        <div className="card">
          <div className="card-title" style={{ marginBottom: 12 }}>Modèles de nommage</div>
          <div className="grid-2">
            <Field label="Films" hint="Variables : {title} {original_title} {year} {resolution} {ext}">
              <input className="input mono" value={a.movieTemplate} onChange={(e) => set({ movieTemplate: e.target.value })} />
            </Field>
            <Field label="Séries et animés" hint="Variables : {title} {year} {season:02} {episode:02} {resolution} {ext}">
              <input className="input mono" value={a.seriesTemplate} onChange={(e) => set({ seriesTemplate: e.target.value })} />
            </Field>
          </div>
          <div className="hint" style={{ marginTop: 10 }}>
            Exemple film : <span className="mono">{a.movieTemplate.replaceAll("{title}", "Dune").replaceAll("{year}", "2021").replaceAll("{ext}", ".mkv").replaceAll("{resolution}", "2160p").replaceAll("{original_title}", "Dune")}</span>
          </div>
        </div>

        <div className="card">
          <div className="card-title" style={{ marginBottom: 4 }}>En arrière-plan</div>
          <Row title="Analyse périodique de la bibliothèque" desc="Détecte les nouveaux fichiers et ceux qui ont disparu. 0 = désactivé.">
            <div className="row gap-6">
              <input className="input" type="number" min={0} max={1440} style={{ width: 90 }} value={a.scanIntervalMinutes} onChange={(e) => set({ scanIntervalMinutes: Math.max(0, Math.min(1440, Number(e.target.value) || 0)) })} />
              <span className="muted">min</span>
            </div>
          </Row>
          <Row title="Actualiser les serveurs maintenant" desc="Déclenche immédiatement l'actualisation de Jellyfin et de Plex (s'ils sont activés ci-dessus).">
            <Button onClick={() => api.automations.refreshServers().then(() => toast({ kind: "success", title: "Actualisation demandée" })).catch((e) => toastError("Actualisation", e))}>Actualiser</Button>
          </Row>
        </div>
        <Callout>Le suivi automatique des nouvelles sorties (surveillance) est assuré par Sonarr et Radarr : utilisez « Envoyer à Sonarr / Radarr » depuis une fiche.</Callout>
      </div>
    </Page>
  );
}
