import { AnimatePresence, motion } from "framer-motion";
import { useMemo, useState } from "react";
import { api } from "../lib/api";
import { bytes, duration, epCode, img, relTime, speed, STATUS_LABEL } from "../lib/format";
import { useAsync, useEvent } from "../lib/hooks";
import { confirmDialog, toast, toastError, useApp } from "../stores/app";
import { Badge, Button, Callout, Empty, ErrorState, Field, Menu, Modal, ModalHead, Page, Progress, Skeleton, ease } from "../components/ui";
import * as I from "../components/icons";
import type { Download } from "../bindings/Download";

const ACTIVE = ["sending", "downloading", "stalled", "paused", "queued_client", "moving"];
const tone = (s: string) => (s === "completed" ? "ok" : s === "error" ? "err" : s === "downloading" ? "accent" : s === "stalled" || s === "paused" || s === "held" ? "warn" : undefined);

export default function Downloads({ mode }: { mode: "active" | "queue" | "history" }) {
  const filter = mode === "active" ? "current" : mode;
  const { data, error, loading, reload, setData } = useAsync(() => api.downloads.list(filter === "current" ? "all" : filter), [filter]);
  const client = useAsync(() => api.downloads.clientStatus(), []);
  const settings = useApp((s) => s.settings);
  const save = useApp((s) => s.saveSettings);
  const go = useApp((s) => s.go);
  const [details, setDetails] = useState<Download | null>(null);

  // live updates pushed by the backend
  useEvent<Download[]>("keepsy://downloads", (list) => {
    if (mode === "active") setData(list.filter((d) => ACTIVE.includes(d.status) || d.status === "completed" || d.status === "error"));
    else reload(true);
  });

  const rows = useMemo(() => {
    const list = data ?? [];
    if (mode === "active") return list.filter((d) => ACTIVE.includes(d.status) || ((d.status === "completed" || d.status === "error") && Date.now() / 1000 - d.updatedAt < 86400));
    return list;
  }, [data, mode]);

  const totalSpeed = rows.reduce((a, d) => a + (d.status === "downloading" ? d.speed : 0), 0);
  const act = async (d: Download, action: string, deleteFiles?: boolean) => {
    try {
      await api.downloads.action(d.id, action, deleteFiles);
      reload(true);
    } catch (e) {
      toastError("Action impossible", e);
    }
  };
  const cancel = async (d: Download) => {
    if (!(await confirmDialog({ title: "Annuler ce téléchargement ?", message: `${d.title}\n\nLe torrent sera retiré du client et les données partielles supprimées.`, confirmLabel: "Annuler le téléchargement", danger: true }))) return;
    act(d, "cancel", true);
  };
  const remove = async (d: Download) => {
    if (!(await confirmDialog({ title: "Retirer de l'historique ?", message: d.title, confirmLabel: "Retirer" }))) return;
    act(d, "remove");
  };

  const titles = { active: ["Téléchargements", "En cours et terminés aujourd'hui, synchronisés avec votre client"], queue: ["File d'attente", "Envoyés au client dans l'ordre de priorité, dans la limite de téléchargements simultanés"], history: ["Historique des téléchargements", "Terminés, annulés et en erreur"] }[mode];

  return (
    <Page
      title={titles[0]}
      sub={titles[1]}
      actions={
        <>
          {mode === "history" && <Button icon={<I.IconTrash size={15} />} onClick={async () => { const n = await api.downloads.clearHistory().catch(() => 0); toast({ kind: "info", title: `${n} entrée(s) retirée(s)` }); reload(true); }}>Nettoyer</Button>}
          {mode !== "history" && totalSpeed > 0 && <Badge tone="accent"><I.IconSpeed size={13} /> {speed(totalSpeed)}</Badge>}
        </>
      }
    >
      {client.data && !client.data.configured && (
        <div style={{ marginBottom: 16 }}>
          <Callout tone="warn">
            Aucun client de téléchargement n'est configuré : les éléments resteront en file d'attente.{" "}
            <a href="#" onClick={(e) => { e.preventDefault(); go("settings", { tab: "integrations" }); }}>Configurer qBittorrent</a>
          </Callout>
        </div>
      )}
      {client.data?.configured && !client.data.connected && (
        <div style={{ marginBottom: 16 }}><Callout tone="err">qBittorrent est injoignable : {client.data.message}</Callout></div>
      )}

      {mode !== "history" && settings && (
        <div className="card row wrap gap-20" style={{ marginBottom: 18, padding: 14 }}>
          <LimitInput label="Limite globale (Kio/s)" value={settings.network.globalDownloadLimit} onChange={(v) => save((s) => ({ ...s, network: { ...s.network, globalDownloadLimit: v } }))} />
          <LimitInput label="Par téléchargement (Kio/s)" value={settings.network.perDownloadLimit} onChange={(v) => save((s) => ({ ...s, network: { ...s.network, perDownloadLimit: v } }))} />
          <LimitInput label="Simultanés" value={settings.network.maxConcurrentDownloads} min={1} max={50} onChange={(v) => save((s) => ({ ...s, network: { ...s.network, maxConcurrentDownloads: Math.max(1, v) } }))} />
          <div className="hint grow">0 = illimité. Les limites sont appliquées directement dans qBittorrent.</div>
        </div>
      )}

      {error && <ErrorState message={error} onRetry={() => reload()} />}
      {loading && !data && <Skeleton h={180} r={14} />}
      {data && !rows.length && (
        <Empty title={mode === "queue" ? "La file est vide" : mode === "history" ? "Aucun historique" : "Aucun téléchargement en cours"} action={<Button onClick={() => go("search")}>Rechercher un titre</Button>}>
          Ouvrez une fiche, onglet « Télécharger », et choisissez une source.
        </Empty>
      )}

      {rows.length > 0 && (
        <div className="list">
          <AnimatePresence initial={false}>
            {rows.map((d) => (
              <motion.div key={d.id} layout initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0, height: 0 }} transition={{ duration: 0.25, ease }} className="dl-row">
                <div className="dl-thumb">{d.posterPath && <img src={img(d.posterPath, "w92")!} alt="" />}</div>
                <div style={{ minWidth: 0 }}>
                  <div className="row gap-6">
                    <b className="truncate">{d.title}</b>
                    {(d.season != null || d.episode != null) && <Badge>{epCode(d.season, d.episode)}</Badge>}
                    {mode === "queue" && d.priority !== 0 && <Badge tone="accent">Priorité {d.priority > 0 ? `+${d.priority}` : d.priority}</Badge>}
                  </div>
                  <div className="muted mono truncate" style={{ fontSize: 11.5, marginTop: 2 }} title={d.releaseTitle}>{d.releaseTitle}</div>
                  {ACTIVE.includes(d.status) || d.status === "completed" ? (
                    <div className="row" style={{ marginTop: 8 }}>
                      <div className="grow"><Progress value={d.progress} /></div>
                      <span className="tnum muted" style={{ fontSize: 12, width: 44, textAlign: "right" }}>{Math.floor(d.progress * 1000) / 10} %</span>
                    </div>
                  ) : d.error ? (
                    <div style={{ color: "var(--err)", fontSize: 12, marginTop: 6 }}>{d.error}</div>
                  ) : null}
                </div>
                <div className="tnum" style={{ fontSize: 12.5 }}>
                  <div>{bytes(d.downloaded)} / {bytes(d.size)}</div>
                  <div className="muted">{d.indexer} · {d.client}</div>
                </div>
                <div className="tnum dl-hide-sm" style={{ fontSize: 12.5 }}>
                  <div>{d.status === "downloading" ? speed(d.speed) : "—"}</div>
                  <div className="muted">{d.status === "downloading" ? `reste ${duration(d.eta)}` : d.completedAt ? relTime(d.completedAt) : relTime(d.createdAt)}</div>
                  {ACTIVE.includes(d.status) && d.swarmSeeds > 0 && (
                    <div className={d.swarmSeeds < 5 ? undefined : "muted"} style={d.swarmSeeds < 5 ? { color: "var(--warn)" } : undefined} title="Sources connectées / sources disponibles dans l'essaim. Peu de sources = vitesse limitée par elles, pas par Keepsy ni par votre connexion.">
                      {d.seeds}/{d.swarmSeeds} source{d.swarmSeeds > 1 ? "s" : ""}{d.swarmSeeds < 5 ? " · peu de sources" : ""}
                    </div>
                  )}
                </div>
                <div><Badge tone={tone(d.status)}>{STATUS_LABEL[d.status] ?? d.status}</Badge></div>
                <div className="row gap-4">
                  {(d.status === "downloading" || d.status === "stalled" || d.status === "queued" || d.status === "queued_client") && <Button size="sm" variant="ghost" iconOnly icon={<I.IconPause size={15} />} title="Pause" onClick={() => act(d, "pause")} />}
                  {(d.status === "paused" || d.status === "held") && <Button size="sm" variant="ghost" iconOnly icon={<I.IconPlay size={15} />} title="Reprendre" onClick={() => act(d, "resume")} />}
                  {(d.status === "error" || d.status === "cancelled") && <Button size="sm" variant="ghost" iconOnly icon={<I.IconRefresh size={15} />} title="Réessayer" onClick={() => act(d, "retry")} />}
                  {d.contentPath && <Button size="sm" variant="ghost" iconOnly icon={<I.IconFolder size={15} />} title="Ouvrir le dossier" onClick={() => api.fs.reveal(d.contentPath!).catch((e) => toastError("Dossier", e))} />}
                  <Menu trigger={(t) => <Button size="sm" variant="ghost" iconOnly icon={<I.IconMore size={16} />} onClick={t} aria-label="Plus" />}>
                    {(close) => (
                      <>
                        <button onClick={() => { close(); setDetails(d); }}><I.IconInfo size={15} /> Détails</button>
                        {d.status !== "completed" && d.status !== "cancelled" && (
                          <>
                            <button onClick={() => { close(); act(d, "top"); }}><I.IconChevronUp size={15} /> Priorité maximale</button>
                            <button onClick={() => { close(); act(d, "up"); }}><I.IconChevronUp size={15} /> Monter la priorité</button>
                            <button onClick={() => { close(); act(d, "down"); }}><I.IconChevronDown size={15} /> Baisser la priorité</button>
                          </>
                        )}
                        {d.infoHash && (ACTIVE.includes(d.status) || d.status === "completed") && (
                          <button onClick={() => { close(); act(d, "relocate"); }}><I.IconFolder size={15} /> Déplacer vers la bibliothèque</button>
                        )}
                        {ACTIVE.includes(d.status) && <button onClick={() => { close(); act(d, "recheck"); }}><I.IconRefresh size={15} /> Revérifier les données</button>}
                        <hr />
                        {d.status !== "completed" && d.status !== "cancelled" && d.status !== "error" ? (
                          <button className="danger" onClick={() => { close(); cancel(d); }}><I.IconClose size={15} /> Annuler</button>
                        ) : (
                          <button className="danger" onClick={() => { close(); remove(d); }}><I.IconTrash size={15} /> Retirer de l'historique</button>
                        )}
                      </>
                    )}
                  </Menu>
                </div>
              </motion.div>
            ))}
          </AnimatePresence>
        </div>
      )}
      <DownloadDetails d={details} onClose={() => setDetails(null)} />
    </Page>
  );
}

function LimitInput({ label, value, onChange, min = 0, max = 10_000_000 }: { label: string; value: number; onChange: (v: number) => void; min?: number; max?: number }) {
  return (
    <Field label={label}>
      <input className="input" style={{ width: 140 }} type="number" min={min} max={max} value={value} onChange={(e) => onChange(Math.min(max, Math.max(min, Number(e.target.value) || 0)))} />
    </Field>
  );
}

function DownloadDetails({ d, onClose }: { d: Download | null; onClose: () => void }) {
  const [limit, setLimit] = useState<number>(0);
  useMemo(() => d && setLimit(d.dlLimit), [d]);
  if (!d) return <Modal open={false} onClose={onClose}>{null}</Modal>;
  const attrs = (() => {
    try {
      return JSON.parse(d.attributes) as { languages?: string[]; resolution?: string; source?: string; videoCodec?: string };
    } catch {
      return {};
    }
  })();
  const rows: [string, string][] = [
    ["Source", d.releaseTitle],
    ["Indexeur", d.indexer],
    ["Client", d.client],
    ["Taille", bytes(d.size)],
    ["Téléchargé", `${bytes(d.downloaded)} (${Math.round(d.progress * 100)} %)`],
    ["Langues déclarées", attrs.languages?.join(", ") || "non indiquées"],
    ["Qualité déclarée", [attrs.resolution, attrs.source, attrs.videoCodec].filter(Boolean).join(" · ") || "—"],
    ["Dossier", d.contentPath || d.savePath || "—"],
    ["Empreinte", d.infoHash || "—"],
    ["Ajouté", relTime(d.createdAt)],
    ["Tentatives", String(d.retries)],
  ];
  return (
    <Modal open onClose={onClose} label="Détails" wide>
      <ModalHead title={d.title} sub={STATUS_LABEL[d.status]} onClose={onClose} />
      {d.error && <Callout tone="err">{d.error}</Callout>}
      <table className="table selectable" style={{ marginTop: 10 }}>
        <tbody>{rows.map(([k, v]) => <tr key={k}><td className="muted" style={{ width: 180 }}>{k}</td><td className={k === "Source" || k === "Empreinte" || k === "Dossier" ? "mono" : undefined}>{v}</td></tr>)}</tbody>
      </table>
      <div className="row" style={{ marginTop: 16 }}>
        <Field label="Limite de vitesse pour ce téléchargement (Kio/s, 0 = illimité)">
          <input className="input" type="number" min={0} value={limit} onChange={(e) => setLimit(Math.max(0, Number(e.target.value) || 0))} style={{ width: 180 }} />
        </Field>
        <Button style={{ marginTop: 22 }} onClick={() => api.downloads.setLimit(d.id, limit).then(() => toast({ kind: "success", title: "Limite appliquée" })).catch((e) => toastError("Limite", e))}>Appliquer</Button>
      </div>
    </Modal>
  );
}
