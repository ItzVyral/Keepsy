import { open } from "@tauri-apps/plugin-dialog";
import { useState, type ReactNode } from "react";
import { api } from "../lib/api";
import { bytes, cx } from "../lib/format";
import { useAsync } from "../lib/hooks";
import { confirmDialog, toast, toastError, useApp } from "../stores/app";
import { Badge, Button, Page, Progress, Segmented, Skeleton, Switch } from "../components/ui";
import { IntegrationCard } from "../components/IntegrationCard";
import * as I from "../components/icons";
import type { Settings } from "../bindings/Settings";

const TABS = [
  { id: "general", label: "Général", icon: <I.IconSettings size={16} /> },
  { id: "appearance", label: "Apparence", icon: <I.IconPalette size={16} /> },
  { id: "storage", label: "Stockage", icon: <I.IconDisk size={16} /> },
  { id: "network", label: "Réseau", icon: <I.IconNetwork size={16} /> },
  { id: "downloads", label: "Téléchargements", icon: <I.IconDownload size={16} /> },
  { id: "integrations", label: "Intégrations", icon: <I.IconPlug size={16} /> },
  { id: "about", label: "À propos", icon: <I.IconInfo size={16} /> },
];

function Row({ title, desc, children }: { title: string; desc?: ReactNode; children: ReactNode }) {
  return (
    <div className="set-row">
      <div className="set-text">
        <div className="set-title">{title}</div>
        {desc && <div className="set-desc">{desc}</div>}
      </div>
      {children}
    </div>
  );
}

const PRESETS = ["#e0785f", "#e6b450", "#5fc48f", "#4fb3bf", "#5b8def", "#a57bea", "#e85d8a", "#d9d4cb"];

export default function SettingsPage({ tab: initial }: { tab?: string }) {
  const [tab, setTab] = useState(initial ?? "general");
  const s = useApp((st) => st.settings);
  const save = useApp((st) => st.saveSettings);
  if (!s) return null;
  const up = <K extends keyof Settings>(k: K, patch: Partial<Settings[K]>) => save((x) => ({ ...x, [k]: { ...x[k], ...patch } }));

  return (
    <Page title="Paramètres" sub="Chaque modification est enregistrée automatiquement">
      <div className="settings-grid">
        <nav className="settings-nav">
          {TABS.map((t) => (
            <button key={t.id} className={cx(tab === t.id && "active")} onClick={() => setTab(t.id)}>{t.icon}{t.label}</button>
          ))}
        </nav>
        <div>
          {tab === "general" && (
            <div className="card">
              <Row title="Langue de l'application" desc="L'interface est actuellement disponible en français.">
                <select className="select" style={{ width: 180 }} value={s.general.language} onChange={(e) => up("general", { language: e.target.value })}><option value="fr">Français</option></select>
              </Row>
              <Row title="Langue des métadonnées" desc="Titres, synopsis et affiches TMDB.">
                <select className="select" style={{ width: 180 }} value={s.metadata.language} onChange={(e) => up("metadata", { language: e.target.value })}>
                  <option value="fr-FR">Français (France)</option><option value="fr-CA">Français (Canada)</option><option value="en-US">Anglais</option><option value="es-ES">Espagnol</option><option value="de-DE">Allemand</option><option value="it-IT">Italien</option>
                </select>
              </Row>
              <Row title="Démarrer avec Windows" desc="Keepsy se lance à l'ouverture de session pour suivre vos téléchargements.">
                <Switch checked={s.general.autostart} onChange={(v) => up("general", { autostart: v })} />
              </Row>
              <Row title="Contenu pour adultes" desc="Inclure les titres pour adultes dans la recherche TMDB.">
                <Switch checked={s.metadata.includeAdult} onChange={(v) => up("metadata", { includeAdult: v })} />
              </Row>
              <Row title="Assistant de configuration" desc="Relancer l'assistant de premier démarrage.">
                <Button onClick={() => up("general", { onboardingDone: false })}>Relancer</Button>
              </Row>
              <Row title="Raccourcis clavier" desc={<>
                <kbd>Ctrl K</kbd> ou <kbd>/</kbd> recherche globale · <kbd>Ctrl B</kbd> réduire le menu · <kbd>Ctrl 1…6</kbd> pages principales · <kbd>Ctrl ,</kbd> paramètres · <kbd>Alt ←</kbd> retour · <kbd>Échap</kbd> fermer
              </>}><span /></Row>
            </div>
          )}

          {tab === "appearance" && (
            <div className="card">
              <Row title="Thème">
                <Segmented id="theme" value={s.general.theme} onChange={(v) => up("general", { theme: v })} options={[{ value: "dark", label: "Sombre" }, { value: "midnight", label: "Minuit" }, { value: "light", label: "Clair" }]} />
              </Row>
              <Row title="Couleur d'accent" desc="« Automatique » reprend la couleur dominante de l'affiche en arrière-plan.">
                <Segmented id="accent" value={s.general.accent.mode} onChange={(v) => up("general", { accent: { ...s.general.accent, mode: v } })} options={[{ value: "auto", label: "Automatique" }, { value: "manual", label: "Couleur" }, { value: "gradient", label: "Dégradé" }, { value: "off", label: "Neutre" }]} />
              </Row>
              {s.general.accent.mode === "manual" && (
                <Row title="Couleur">
                  <div className="row gap-6">
                    {PRESETS.map((c) => <button key={c} className={cx("swatch", s.general.accent.color === c && "active")} style={{ background: c }} onClick={() => up("general", { accent: { ...s.general.accent, color: c } })} aria-label={c} />)}
                    <input type="color" value={s.general.accent.color} onChange={(e) => up("general", { accent: { ...s.general.accent, color: e.target.value } })} style={{ width: 36, height: 30, background: "none", border: 0 }} />
                  </div>
                </Row>
              )}
              {s.general.accent.mode === "gradient" && (
                <Row title="Dégradé" desc={<span style={{ display: "inline-block", width: 160, height: 8, borderRadius: 8, background: `linear-gradient(90deg, ${s.general.accent.gradientFrom}, ${s.general.accent.gradientTo})` }} />}>
                  <div className="row gap-6">
                    <input type="color" value={s.general.accent.gradientFrom} onChange={(e) => up("general", { accent: { ...s.general.accent, gradientFrom: e.target.value } })} />
                    <span className="muted">→</span>
                    <input type="color" value={s.general.accent.gradientTo} onChange={(e) => up("general", { accent: { ...s.general.accent, gradientTo: e.target.value } })} />
                  </div>
                </Row>
              )}
              <Row title="Fond dynamique" desc="Une affiche de votre bibliothèque, floutée, en arrière-plan.">
                <Switch checked={s.general.dynamicBackground} onChange={(v) => up("general", { dynamicBackground: v })} />
              </Row>
              <Row title="Changement d'affiche" desc={`Toutes les ${s.general.backgroundIntervalSecs} secondes`}>
                <input type="range" min={15} max={300} step={5} value={s.general.backgroundIntervalSecs} onChange={(e) => up("general", { backgroundIntervalSecs: Number(e.target.value) })} disabled={!s.general.dynamicBackground} />
              </Row>
              <Row title="Intensité du flou" desc={`${s.general.backgroundBlur} px`}>
                <input type="range" min={20} max={120} step={5} value={s.general.backgroundBlur} onChange={(e) => up("general", { backgroundBlur: Number(e.target.value) })} />
              </Row>
              <Row title="Animations" desc="« Système » respecte le réglage « Effets d'animation » de Windows.">
                <Segmented id="anim" value={s.general.animations} onChange={(v) => up("general", { animations: v })} options={[{ value: "system", label: "Système" }, { value: "on", label: "Activées" }, { value: "off", label: "Désactivées" }]} />
              </Row>
            </div>
          )}

          {tab === "storage" && <Storage s={s} up={up} />}

          {tab === "network" && (
            <div className="card">
              <Row title="Limite de téléchargement globale" desc="Kio/s, 0 = illimité. Appliquée dans qBittorrent.">
                <input className="input" type="number" min={0} style={{ width: 140 }} value={s.network.globalDownloadLimit} onChange={(e) => up("network", { globalDownloadLimit: Math.max(0, Number(e.target.value) || 0) })} />
              </Row>
              <Row title="Limite d'envoi globale" desc="Kio/s, 0 = illimité.">
                <input className="input" type="number" min={0} style={{ width: 140 }} value={s.network.globalUploadLimit} onChange={(e) => up("network", { globalUploadLimit: Math.max(0, Number(e.target.value) || 0) })} />
              </Row>
              <Row title="Limite par téléchargement" desc="Valeur par défaut des nouveaux téléchargements (Kio/s, 0 = illimité).">
                <input className="input" type="number" min={0} style={{ width: 140 }} value={s.network.perDownloadLimit} onChange={(e) => up("network", { perDownloadLimit: Math.max(0, Number(e.target.value) || 0) })} />
              </Row>
              <Row title="Téléchargements simultanés" desc="Au-delà, les éléments attendent dans la file de Keepsy.">
                <input className="input" type="number" min={1} max={50} style={{ width: 140 }} value={s.network.maxConcurrentDownloads} onChange={(e) => up("network", { maxConcurrentDownloads: Math.min(50, Math.max(1, Number(e.target.value) || 1)) })} />
              </Row>
              <Row title="Connexions maximales" desc="Nombre total de connexions du client.">
                <input className="input" type="number" min={10} max={5000} style={{ width: 140 }} value={s.network.maxConnections} onChange={(e) => up("network", { maxConnections: Math.max(10, Number(e.target.value) || 10) })} />
              </Row>
              <Row title="Délai des requêtes" desc="Secondes avant d'abandonner une requête vers un service.">
                <input className="input" type="number" min={3} max={300} style={{ width: 140 }} value={s.network.requestTimeoutSecs} onChange={(e) => up("network", { requestTimeoutSecs: Math.min(300, Math.max(3, Number(e.target.value) || 20)) })} />
              </Row>
              <Row title="Proxy" desc="Pour les requêtes de Keepsy vers TMDB, Prowlarr, OpenSubtitles… (pas pour le client de téléchargement).">
                <Switch checked={s.network.proxyEnabled} onChange={(v) => up("network", { proxyEnabled: v })} />
              </Row>
              {s.network.proxyEnabled && (
                <Row title="Adresse du proxy" desc="http://hôte:port ou socks5://hôte:port">
                  <input className="input" style={{ width: 280 }} value={s.network.proxyUrl} onChange={(e) => up("network", { proxyUrl: e.target.value })} placeholder="socks5://127.0.0.1:1080" />
                </Row>
              )}
            </div>
          )}

          {tab === "downloads" && (
            <div className="card">
              <Row title="Langues préférées" desc="Ordre de préférence pour classer les sources (déclarées par leur nom).">
                <TagEditor value={s.downloads.preferredLanguages} options={["VF", "VFF", "VFQ", "MULTI", "VOSTFR", "VO", "VOSTEN"]} onChange={(v) => up("downloads", { preferredLanguages: v })} />
              </Row>
              <Row title="Résolutions préférées">
                <TagEditor value={s.downloads.preferredResolutions} options={["2160p", "1440p", "1080p", "720p", "480p"]} onChange={(v) => up("downloads", { preferredResolutions: v })} />
              </Row>
              <Row title="Langues des sous-titres" desc="Codes ISO (fr, en…), par ordre de préférence.">
                <TagEditor value={s.subtitles.languages} options={["fr", "en", "es", "de", "it", "pt", "ja"]} onChange={(v) => up("subtitles", { languages: v })} />
              </Row>
              <Row title="Sous-titres pour malentendants" desc="Autoriser les versions SDH lors de la récupération automatique.">
                <Switch checked={s.subtitles.hearingImpaired} onChange={(v) => up("subtitles", { hearingImpaired: v })} />
              </Row>
              <Row title="Télécharger directement dans la bibliothèque" desc={s.storage.moviesDir || s.storage.seriesDir || s.storage.animeDir ? "Les fichiers sont enregistrés dans Films, Séries ou Animés (un dossier par titre) au lieu du dossier de téléchargement." : "Définissez d'abord vos dossiers Films, Séries et Animés (onglet Stockage)."}>
                <Switch checked={s.downloads.directToLibrary} onChange={(v) => up("downloads", { directToLibrary: v })} />
              </Row>
              <Row title="Catégorie dans le client" desc="Les torrents de Keepsy sont rangés dans cette catégorie qBittorrent.">
                <input className="input" style={{ width: 180 }} value={s.downloads.category} onChange={(e) => up("downloads", { category: e.target.value.replace(/[^\w-]/g, "").slice(0, 40) || "keepsy" })} />
              </Row>
              <Row title="Notification de fin" desc="Notification Windows quand un téléchargement se termine.">
                <Switch checked={s.downloads.notifyOnComplete} onChange={(v) => up("downloads", { notifyOnComplete: v })} />
              </Row>
              <Row title="Nouvelle tentative automatique" desc={`Jusqu'à ${s.downloads.maxRetries} tentatives en cas d'échec d'envoi.`}>
                <Switch checked={s.downloads.autoRetry} onChange={(v) => up("downloads", { autoRetry: v })} />
              </Row>
            </div>
          )}

          {tab === "integrations" && <Integrations />}

          {tab === "about" && <About />}
        </div>
      </div>
    </Page>
  );
}

function TagEditor({ value, options, onChange }: { value: string[]; options: string[]; onChange: (v: string[]) => void }) {
  return (
    <div className="row wrap gap-6" style={{ maxWidth: 420, justifyContent: "flex-end" }}>
      {options.map((o) => {
        const i = value.indexOf(o);
        return (
          <button key={o} className="chip" aria-pressed={i >= 0} onClick={() => onChange(i >= 0 ? value.filter((x) => x !== o) : [...value, o])}>
            {i >= 0 && <span className="count">{i + 1}</span>}{o}
          </button>
        );
      })}
    </div>
  );
}

function Storage({ s, up }: { s: Settings; up: <K extends keyof Settings>(k: K, p: Partial<Settings[K]>) => void }) {
  const disks = useAsync(() => api.fs.disks(), []);
  const pick = async (key: "downloadDir" | "moviesDir" | "seriesDir" | "animeDir") => {
    const p = await open({ directory: true, multiple: false, title: "Choisir un dossier" });
    if (typeof p === "string") up("storage", { [key]: p } as Partial<Settings["storage"]>);
  };
  const dir = (key: "downloadDir" | "moviesDir" | "seriesDir" | "animeDir", title: string, desc: string) => (
    <Row title={title} desc={s.storage[key] || desc}>
      <div className="row gap-6">
        {s.storage[key] && <Button size="sm" variant="ghost" onClick={() => up("storage", { [key]: "" } as Partial<Settings["storage"]>)}>Retirer</Button>}
        <Button size="sm" icon={<I.IconFolder size={14} />} onClick={() => pick(key)}>Choisir…</Button>
      </div>
    </Row>
  );
  return (
    <div className="col gap-20">
      <div className="card">
        {dir("downloadDir", "Dossier de téléchargement", "Non défini : le dossier par défaut de qBittorrent sera utilisé.")}
        {dir("moviesDir", "Dossier des films", "Destination du rangement automatique des films.")}
        {dir("seriesDir", "Dossier des séries", "Destination du rangement automatique des séries.")}
        {dir("animeDir", "Dossier des animés", "Destination des animés (sinon : dossier des séries).")}
        <div className="hint" style={{ paddingTop: 12 }}>Les emplacements analysés par la bibliothèque se gèrent dans Bibliothèque › Emplacements (plusieurs disques possibles).</div>
      </div>
      <div className="card">
        <div className="card-title" style={{ marginBottom: 12 }}>Disques</div>
        {disks.loading && <Skeleton h={60} />}
        <div className="col gap-14">
          {disks.data?.map((d) => (
            <div key={d.mountPoint}>
              <div className="row" style={{ marginBottom: 6 }}>
                <I.IconDisk size={18} />
                <b>{d.mountPoint}</b>
                <span className="muted">{d.name}</span>
                {d.removable && <Badge>Amovible</Badge>}
                <div className="spacer" />
                <span className="tnum">{bytes(d.available)} libres sur {bytes(d.total)}</span>
              </div>
              <Progress value={1 - d.available / Math.max(1, d.total)} />
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

function Integrations() {
  const { data, loading, reload } = useAsync(() => api.integrations.list(), []);
  const groups: [string, string][] = [["metadata", "Métadonnées"], ["indexers", "Indexeurs"], ["clients", "Client de téléchargement"], ["automation", "Automatisation"], ["subtitles", "Sous-titres"], ["servers", "Serveurs multimédia"]];
  if (loading) return <Skeleton h={300} />;
  return (
    <div className="col gap-20">
      {groups.map(([cat, label]) => {
        const items = data?.filter((i) => i.category === cat) ?? [];
        if (!items.length) return null;
        return (
          <section key={cat} className="col gap-14">
            <h2 style={{ fontSize: 17 }}>{label}</h2>
            {items.map((i) => <IntegrationCard key={i.id} view={i} onSaved={() => reload(true)} />)}
          </section>
        );
      })}
    </div>
  );
}

function About() {
  const info = useAsync(() => api.appInfo(), []);
  const ffprobe = useAsync(() => api.library.probeAvailable(), []);
  const reset = async () => {
    if (!(await confirmDialog({ title: "Réinitialiser les préférences ?", message: "Apparence, réseau, téléchargements et automatisations reviennent aux valeurs par défaut. Vos dossiers, intégrations et votre bibliothèque sont conservés.", confirmLabel: "Réinitialiser", danger: true }))) return;
    try {
      const s = await api.settings.reset();
      useApp.setState({ settings: s });
      toast({ kind: "success", title: "Préférences réinitialisées" });
    } catch (e) {
      toastError("Réinitialisation", e);
    }
  };
  return (
    <div className="card">
      <Row title="Version" desc="Keepsy — Ultimate Media Manager"><Badge>{info.data?.version ?? "…"}</Badge></Row>
      <Row title="Données de l'application" desc={<span className="mono selectable">{info.data?.dataDir}</span>}><span /></Row>
      <Row title="Analyse technique (ffprobe)" desc="Nécessaire pour vérifier les pistes audio et sous-titres réelles des fichiers. Installez FFmpeg et ajoutez-le au PATH.">
        {ffprobe.data ? <Badge tone="ok">Détecté</Badge> : <Badge tone="warn">Introuvable</Badge>}
      </Row>
      <Row title="Réinitialiser les préférences"><Button variant="danger" onClick={reset}>Réinitialiser</Button></Row>
      <div className="hint" style={{ paddingTop: 12 }}>
        Keepsy utilise l'API TMDB mais n'est ni approuvé ni certifié par TMDB. Keepsy ne contourne aucune protection (DRM) : il pilote les services que vous configurez, et vous restez responsable du respect des droits de distribution.
      </div>
    </div>
  );
}
