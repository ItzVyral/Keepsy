import { open } from "@tauri-apps/plugin-dialog";
import { useMemo, useState } from "react";
import { api, errorMessage } from "../lib/api";
import { bytes, epCode, img, relTime } from "../lib/format";
import { useAsync, useEvent } from "../lib/hooks";
import { confirmDialog, toast, toastError, useApp } from "../stores/app";
import { Badge, Button, Callout, Empty, ErrorState, Menu, Modal, ModalHead, Page, Poster, Progress, SectionHead, Segmented, Skeleton, Tabs } from "../components/ui";
import * as I from "../components/icons";
import type { LibraryItem } from "../bindings/LibraryItem";
import type { MediaFile } from "../bindings/MediaFile";
import type { ScanProgress } from "../bindings/ScanProgress";
import type { MediaSummary } from "../bindings/MediaSummary";
import type { RenamePlan } from "../bindings/RenamePlan";

const TITLES: Record<string, [string, string]> = {
  all: ["Bibliothèque", "Tous vos médias, sur tous vos disques"],
  movie: ["Films", "Les films de votre bibliothèque"],
  tv: ["Séries", "Les séries de votre bibliothèque"],
  anime: ["Animés", "Séries, films et OAV d'animation japonaise"],
};

export default function Library({ kind }: { kind: "all" | "movie" | "tv" | "anime" }) {
  const [tab, setTab] = useState<"media" | "roots" | "unmatched" | "duplicates" | "missing">("media");
  const [scan, setScan] = useState<ScanProgress | null>(null);
  const counts = useAsync(() => Promise.all([api.library.unmatched(), api.library.duplicates(), api.library.missingFiles()]), []);
  useEvent<ScanProgress>("keepsy://library-scan", (p) => {
    setScan(p.done ? null : p);
    if (p.done) {
      counts.reload(true);
      if (p.phase !== "error") toast({ kind: "success", title: "Analyse terminée", message: p.message });
    }
  });
  const [t, sub] = TITLES[kind];
  const startScan = async () => {
    try {
      await api.library.scan();
    } catch (e) {
      toastError("Analyse", e);
    }
  };

  return (
    <Page
      title={t}
      sub={sub}
      actions={<Button icon={<I.IconRefresh size={16} />} onClick={startScan} loading={!!scan}>Analyser</Button>}
    >
      {scan && (
        <div className="card" style={{ marginBottom: 18, padding: 14 }}>
          <div className="row" style={{ marginBottom: 8 }}>
            <b>{scan.phase === "match" ? "Identification des médias" : "Analyse des dossiers"}</b>
            <span className="muted truncate grow" style={{ fontSize: 12 }}>{scan.message}</span>
            <span className="muted tnum" style={{ fontSize: 12 }}>{scan.current} / {scan.total}</span>
          </div>
          <Progress value={scan.total ? scan.current / scan.total : 0} indeterminate={!scan.total} />
        </div>
      )}
      {kind === "all" && (
        <Tabs
          id="lib"
          value={tab}
          onChange={setTab}
          tabs={[
            { value: "media", label: "Médias" },
            { value: "roots", label: "Emplacements" },
            { value: "unmatched", label: "À identifier", count: counts.data?.[0].length },
            { value: "duplicates", label: "Doublons", count: counts.data?.[1].length },
            { value: "missing", label: "Fichiers manquants", count: counts.data?.[2].length },
          ]}
        />
      )}
      {(kind !== "all" || tab === "media") && <MediaGrid kind={kind} />}
      {kind === "all" && tab === "roots" && <Roots />}
      {kind === "all" && tab === "unmatched" && <Unmatched files={counts.data?.[0] ?? []} reload={() => counts.reload(true)} />}
      {kind === "all" && tab === "duplicates" && <Duplicates groups={counts.data?.[1] ?? []} reload={() => counts.reload(true)} />}
      {kind === "all" && tab === "missing" && <Missing files={counts.data?.[2] ?? []} reload={() => counts.reload(true)} />}
    </Page>
  );
}

/* ------------------------------------------------------------------ media */

function MediaGrid({ kind }: { kind: string }) {
  const settings = useApp((s) => s.settings);
  const save = useApp((s) => s.saveSettings);
  const go = useApp((s) => s.go);
  const view = (settings?.general.libraryView ?? "grid") as "grid" | "list" | "categories";
  const [sort, setSort] = useState("added");
  const [filter, setFilter] = useState("");
  const { data, error, loading, reload } = useAsync(() => api.library.items(kind, sort), [kind, sort]);
  useEvent("keepsy://library-changed", () => reload(true));
  const openDetail = useApp((s) => s.openDetail);
  const [renameFor, setRenameFor] = useState<LibraryItem | null>(null);

  const items = useMemo(() => (data ?? []).filter((i) => !filter || i.media.title.toLowerCase().includes(filter.toLowerCase()) || i.media.originalTitle.toLowerCase().includes(filter.toLowerCase())), [data, filter]);
  const open = (i: LibraryItem) => openDetail({ mediaType: i.media.mediaType as "movie", tmdbId: i.media.tmdbId, tab: "files" });

  const categories = useMemo(() => {
    const map = new Map<string, LibraryItem[]>();
    for (const i of items) for (const g of (JSON.parse(i.media.genres || "[]") as string[]).slice(0, 2)) map.set(g, [...(map.get(g) ?? []), i]);
    return [...map.entries()].sort((a, b) => b[1].length - a[1].length);
  }, [items]);

  return (
    <>
      <div className="row" style={{ marginBottom: 20 }}>
        <div className="input-icon" style={{ width: 280 }}>
          <I.IconFilter size={16} />
          <input className="input" placeholder="Filtrer…" value={filter} onChange={(e) => setFilter(e.target.value)} />
        </div>
        <select className="select" style={{ width: 180 }} value={sort} onChange={(e) => setSort(e.target.value)} aria-label="Trier">
          <option value="added">Ajout récent</option>
          <option value="title">Titre</option>
          <option value="year">Année</option>
          <option value="rating">Note</option>
          <option value="size">Taille</option>
        </select>
        <div className="spacer" />
        <span className="muted" style={{ fontSize: 12.5 }}>{items.length} titre(s)</span>
        <Segmented
          id="libview"
          value={view}
          onChange={(v) => save((s) => ({ ...s, general: { ...s.general, libraryView: v } }))}
          options={[
            { value: "grid", label: <I.IconGrid size={15} /> },
            { value: "list", label: <I.IconList size={15} /> },
            { value: "categories", label: <I.IconLayers size={15} /> },
          ]}
        />
      </div>
      {error && <ErrorState message={error} onRetry={() => reload()} />}
      {loading && !data && <div className="poster-grid">{Array.from({ length: 12 }, (_, i) => <Skeleton key={i} h={240} r={12} />)}</div>}
      {data && !items.length && (
        <Empty
          title={filter ? "Aucun titre ne correspond" : "Votre bibliothèque est vide"}
          action={!filter && <Button variant="primary" icon={<I.IconFolderAdd size={16} />} onClick={() => go("library")}>Ajouter un emplacement</Button>}
        >
          {filter ? "Modifiez le filtre." : "Ajoutez un dossier de films, séries ou animés dans l'onglet Emplacements : Keepsy l'analysera et identifiera chaque fichier."}
        </Empty>
      )}
      {view === "grid" && (
        <div className="poster-grid">
          {items.map((i) => (
            <Poster
              key={i.media.id}
              item={i.media}
              favorite={i.media.favorite}
              onClick={() => open(i)}
              badge={i.bestResolution ? <span className="badge">{i.bestResolution}</span> : null}
              sub={i.media.mediaType === "tv" ? `${i.episodeCount} ép. · ${bytes(i.totalSize, 0)}` : `${i.media.year ?? ""} · ${bytes(i.totalSize, 0)}`}
            />
          ))}
        </div>
      )}
      {view === "list" && items.length > 0 && (
        <div className="list">
          {items.map((i) => (
            <div key={i.media.id} className="list-row clickable" onClick={() => open(i)}>
              <div className="dl-thumb" style={{ width: 40 }}>{i.media.posterPath && <img src={img(i.media.posterPath, "w92")!} alt="" />}</div>
              <div className="grow">
                <div style={{ fontWeight: 700 }} className="truncate">{i.media.title} <span className="muted" style={{ fontWeight: 400 }}>{i.media.year}</span></div>
                <div className="muted truncate" style={{ fontSize: 12 }}>{(JSON.parse(i.media.genres || "[]") as string[]).join(", ")}</div>
              </div>
              {i.media.isAnime && <Badge>Animé</Badge>}
              {i.bestResolution && <Badge>{i.bestResolution}</Badge>}
              <span className="muted tnum" style={{ width: 120, textAlign: "right", fontSize: 12.5 }}>{i.media.mediaType === "tv" ? `${i.seasonCount} saison(s) · ${i.episodeCount} ép.` : `${i.fileCount} fichier(s)`}</span>
              <span className="tnum" style={{ width: 80, textAlign: "right" }}>{bytes(i.totalSize)}</span>
              <span className="muted" style={{ width: 110, textAlign: "right", fontSize: 12 }}>{relTime(i.firstAdded)}</span>
              <Menu trigger={(t) => <Button size="sm" variant="ghost" iconOnly icon={<I.IconMore size={16} />} onClick={(e) => { e.stopPropagation(); t(); }} aria-label="Actions" />}>
                {(close) => (
                  <div onClick={(e) => e.stopPropagation()}>
                    <button onClick={() => { close(); setRenameFor(i); }}><I.IconEdit size={15} /> Renommer / ranger…</button>
                    <button onClick={() => { close(); open(i); }}><I.IconEye size={15} /> Voir les fichiers</button>
                  </div>
                )}
              </Menu>
            </div>
          ))}
        </div>
      )}
      {view === "categories" &&
        categories.map(([g, list]) => (
          <section key={g} style={{ marginBottom: 30 }}>
            <SectionHead title={g} sub={`${list.length} titre(s)`} />
            <div className="poster-row">{list.map((i) => <Poster key={i.media.id} item={i.media} onClick={() => open(i)} />)}</div>
          </section>
        ))}
      <RenameModal item={renameFor} onClose={() => setRenameFor(null)} />
    </>
  );
}

function RenameModal({ item, onClose }: { item: LibraryItem | null; onClose: () => void }) {
  const roots = useAsync(() => api.library.roots(), []);
  const [target, setTarget] = useState<number | undefined>(undefined);
  const [plan, setPlan] = useState<RenamePlan[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [files, setFiles] = useState<MediaFile[]>([]);
  const load = async (t?: number) => {
    if (!item) return;
    try {
      const f = await api.library.files(item.media.id);
      setFiles(f);
      setPlan(await api.library.renamePreview(f.filter((x) => !x.missing).map((x) => x.id), t));
    } catch (e) {
      toastError("Aperçu impossible", e);
    }
  };
  useMemo(() => {
    setPlan(null);
    setTarget(undefined);
    if (item) load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [item?.media.id]);
  const apply = async () => {
    setBusy(true);
    try {
      const r = await api.library.renameApply(files.filter((x) => !x.missing).map((x) => x.id), target);
      toast({ kind: r.errors.length ? "warning" : "success", title: `${r.done} fichier(s) renommé(s)`, message: r.errors.slice(0, 3).join("\n") || undefined });
      onClose();
    } catch (e) {
      toastError("Renommage", e);
    } finally {
      setBusy(false);
    }
  };
  const changes = plan?.filter((p) => p.from !== p.to) ?? [];
  return (
    <Modal open={!!item} onClose={onClose} wide label="Renommer">
      <ModalHead title={`Renommer et ranger — ${item?.media.title ?? ""}`} sub="Selon les modèles de nommage définis dans Paramètres › Automatisations. Les sous-titres associés suivent." onClose={onClose} />
      <div className="row" style={{ marginBottom: 14 }}>
        <span className="label">Déplacer vers</span>
        <select className="select" style={{ width: 360 }} value={target ?? ""} onChange={(e) => { const v = e.target.value ? Number(e.target.value) : undefined; setTarget(v); load(v); }}>
          <option value="">Emplacement actuel</option>
          {roots.data?.map((r) => <option key={r.root.id} value={r.root.id}>{r.root.path}</option>)}
        </select>
      </div>
      {!plan ? <Skeleton h={80} /> : !changes.length ? <Callout>Tous les fichiers respectent déjà le modèle.</Callout> : (
        <div className="list" style={{ maxHeight: 360, overflowY: "auto" }}>
          {changes.map((p) => (
            <div key={p.fileId} className="list-row" style={{ display: "block" }}>
              <div className="mono muted truncate">{p.from}</div>
              <div className="mono truncate" style={{ color: p.conflict ? "var(--err)" : "var(--accent)" }}>→ {p.to}{p.conflict ? "  (existe déjà, ignoré)" : ""}</div>
            </div>
          ))}
        </div>
      )}
      <div className="modal-foot">
        <Button onClick={onClose}>Annuler</Button>
        <Button variant="primary" onClick={apply} loading={busy} disabled={!changes.length}>Appliquer ({changes.length})</Button>
      </div>
    </Modal>
  );
}

/* ------------------------------------------------------------------ roots */

function Roots() {
  const { data, error, loading, reload } = useAsync(() => api.library.roots(), []);
  useEvent("keepsy://library-changed", () => reload(true));
  const add = async (kind: string) => {
    const p = await open({ directory: true, multiple: false, title: "Choisir un dossier" });
    if (typeof p !== "string") return;
    try {
      await api.library.addRoot(p, kind);
      toast({ kind: "success", title: "Emplacement ajouté", message: "Analyse en cours…" });
      reload(true);
    } catch (e) {
      toastError("Emplacement refusé", e);
    }
  };
  const remove = async (id: number, path: string) => {
    if (!(await confirmDialog({ title: "Retirer cet emplacement ?", message: `${path}\n\nKeepsy oubliera ce dossier. Aucun fichier ne sera supprimé du disque.`, confirmLabel: "Retirer", danger: true }))) return;
    await api.library.removeRoot(id).catch((e) => toastError("Retrait", e));
    reload(true);
  };
  const KIND: Record<string, string> = { movie: "Films", tv: "Séries", anime: "Animés", mixed: "Mixte" };
  return (
    <div className="col gap-14">
      <div className="row wrap">
        <Button variant="primary" icon={<I.IconMovie size={16} />} onClick={() => add("movie")}>Dossier de films</Button>
        <Button icon={<I.IconSeries size={16} />} onClick={() => add("tv")}>Dossier de séries</Button>
        <Button icon={<I.IconAnime size={16} />} onClick={() => add("anime")}>Dossier d'animés</Button>
        <Button icon={<I.IconFolder size={16} />} onClick={() => add("mixed")}>Dossier mixte</Button>
      </div>
      {error && <ErrorState message={error} />}
      {loading && <Skeleton h={80} />}
      {data && !data.length && <Empty title="Aucun emplacement">Ajoutez un ou plusieurs dossiers, sur un ou plusieurs disques.</Empty>}
      {data && data.length > 0 && (
        <div className="list">
          {data.map((r) => (
            <div key={r.root.id} className="list-row">
              <I.IconDisk size={22} />
              <div className="grow">
                <div className="row gap-6"><b className="truncate">{r.root.path}</b><Badge>{KIND[r.root.kind]}</Badge>{!r.exists && <Badge tone="err">Inaccessible</Badge>}</div>
                <div className="muted" style={{ fontSize: 12.5, marginTop: 2 }}>
                  {r.fileCount} fichier(s) · {bytes(r.totalSize)} · analysé {relTime(r.root.lastScan)}
                  {r.disk && ` · disque ${r.disk.mountPoint} : ${bytes(r.disk.available)} libres sur ${bytes(r.disk.total)}`}
                </div>
                {r.disk && <div style={{ marginTop: 8, maxWidth: 380 }}><Progress value={1 - r.disk.available / Math.max(1, r.disk.total)} height={4} /></div>}
              </div>
              <Button size="sm" variant="ghost" icon={<I.IconRefresh size={14} />} onClick={() => api.library.scan(r.root.id).catch((e) => toastError("Analyse", e))}>Analyser</Button>
              <Button size="sm" variant="ghost" iconOnly icon={<I.IconFolder size={15} />} onClick={() => api.fs.reveal(r.root.path).catch((e) => toastError("Dossier", e))} aria-label="Ouvrir" />
              <Button size="sm" variant="ghost" iconOnly icon={<I.IconTrash size={15} />} onClick={() => remove(r.root.id, r.root.path)} aria-label="Retirer" />
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

/* ------------------------------------------------------------------ unmatched / manual match */

function Unmatched({ files, reload }: { files: MediaFile[]; reload: () => void }) {
  const [sel, setSel] = useState<Set<number>>(new Set());
  const [matchOpen, setMatchOpen] = useState(false);
  if (!files.length) return <Empty title="Tout est identifié">Chaque fichier de vos dossiers est associé à un titre.</Empty>;
  const toggle = (id: number) => setSel((s) => { const n = new Set(s); n.has(id) ? n.delete(id) : n.add(id); return n; });
  return (
    <div className="col gap-14">
      <div className="row">
        <Button size="sm" onClick={() => setSel(sel.size === files.length ? new Set() : new Set(files.map((f) => f.id)))}>{sel.size === files.length ? "Tout désélectionner" : "Tout sélectionner"}</Button>
        <Button size="sm" variant="primary" disabled={!sel.size} icon={<I.IconLink size={14} />} onClick={() => setMatchOpen(true)}>Associer {sel.size || ""} fichier(s)…</Button>
      </div>
      <div className="list">
        {files.map((f) => (
          <div key={f.id} className="list-row clickable" onClick={() => toggle(f.id)}>
            <span className={`checkbox ${sel.has(f.id) ? "on" : ""}`}>{sel.has(f.id) && <I.IconCheck size={12} />}</span>
            <div className="grow">
              <div className="mono truncate">{f.path}</div>
              <div className="muted" style={{ fontSize: 12 }}>Détecté : « {f.parsedTitle || "?"} »{f.parsedYear ? ` (${f.parsedYear})` : ""} {epCode(f.season, f.episode)} · {bytes(f.size)}</div>
            </div>
          </div>
        ))}
      </div>
      <MatchModal open={matchOpen} fileIds={[...sel]} initial={files.find((f) => sel.has(f.id))?.parsedTitle ?? ""} onClose={() => setMatchOpen(false)} onDone={() => { setSel(new Set()); reload(); }} />
    </div>
  );
}

export function MatchModal({ open, fileIds, initial, onClose, onDone }: { open: boolean; fileIds: number[]; initial: string; onClose: () => void; onDone: () => void }) {
  const [q, setQ] = useState(initial);
  const [res, setRes] = useState<MediaSummary[]>([]);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useMemo(() => setQ(initial), [initial]);
  const search = async () => {
    setErr(null);
    try {
      setRes((await api.search.media(q)).results);
    } catch (e) {
      setErr(errorMessage(e));
    }
  };
  const pick = async (m: MediaSummary) => {
    setBusy(true);
    try {
      await api.library.match(fileIds, m.mediaType, m.tmdbId);
      toast({ kind: "success", title: "Association enregistrée", message: `${fileIds.length} fichier(s) → ${m.title}` });
      onDone();
      onClose();
    } catch (e) {
      toastError("Association", e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Modal open={open} onClose={onClose} label="Associer">
      <ModalHead title="Associer à un titre" sub={`${fileIds.length} fichier(s) sélectionné(s)`} onClose={onClose} />
      <div className="row" style={{ marginBottom: 12 }}>
        <input className="input" value={q} onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => e.key === "Enter" && search()} autoFocus />
        <Button onClick={search}>Chercher</Button>
      </div>
      {err && <Callout tone="err">{err}</Callout>}
      <div className="list" style={{ maxHeight: 380, overflowY: "auto" }}>
        {res.map((m) => (
          <button key={`${m.mediaType}${m.tmdbId}`} className="list-row clickable" style={{ textAlign: "left" }} onClick={() => pick(m)} disabled={busy}>
            <div className="dl-thumb" style={{ width: 34 }}>{m.posterPath && <img src={img(m.posterPath, "w92")!} alt="" />}</div>
            <div className="grow">
              <b>{m.title}</b> <span className="muted">{m.year}</span>
              <div className="muted" style={{ fontSize: 12 }}>{m.isAnime ? "Animé" : m.mediaType === "movie" ? "Film" : "Série"} · {m.originalTitle}</div>
            </div>
          </button>
        ))}
      </div>
    </Modal>
  );
}

/* ------------------------------------------------------------------ duplicates & missing */

function Duplicates({ groups, reload }: { groups: { title: string; season: number | null; episode: number | null; files: MediaFile[] }[]; reload: () => void }) {
  if (!groups.length) return <Empty title="Aucun doublon">Aucun titre (ou épisode) n'est présent en plusieurs exemplaires.</Empty>;
  const trash = async (f: MediaFile) => {
    if (!(await confirmDialog({ title: "Mettre à la corbeille ?", message: f.path, confirmLabel: "Mettre à la corbeille", danger: true }))) return;
    await api.library.trash(f.id).then(reload).catch((e) => toastError("Suppression", e));
  };
  return (
    <div className="col gap-14">
      {groups.map((g, i) => (
        <div key={i} className="card" style={{ padding: 0 }}>
          <div style={{ padding: "12px 16px", fontWeight: 700 }}>{g.title} {epCode(g.season, g.episode)}</div>
          {g.files.map((f) => (
            <div key={f.id} className="list-row">
              <div className="grow mono truncate">{f.path}</div>
              {f.resolution && <Badge>{f.resolution}</Badge>}
              <span className="tnum">{bytes(f.size)}</span>
              <Button size="sm" variant="ghost" iconOnly icon={<I.IconFolder size={15} />} onClick={() => api.fs.reveal(f.path)} aria-label="Dossier" />
              <Button size="sm" variant="ghost" iconOnly icon={<I.IconTrash size={15} />} onClick={() => trash(f)} aria-label="Corbeille" />
            </div>
          ))}
        </div>
      ))}
    </div>
  );
}

function Missing({ files, reload }: { files: MediaFile[]; reload: () => void }) {
  if (!files.length) return <Empty title="Aucun fichier manquant">Tous les fichiers connus sont présents sur le disque.</Empty>;
  const forget = async () => {
    if (!(await confirmDialog({ title: "Oublier les fichiers manquants ?", message: `${files.length} entrée(s) seront retirées de la bibliothèque. Les disques ne sont pas modifiés.`, confirmLabel: "Oublier" }))) return;
    await api.library.forgetMissing().then(reload).catch((e) => toastError("Nettoyage", e));
  };
  return (
    <div className="col gap-14">
      <Callout tone="warn">Ces fichiers ont disparu depuis la dernière analyse (disque débranché, fichier déplacé ou supprimé).</Callout>
      <div><Button onClick={forget} icon={<I.IconTrash size={15} />}>Oublier ces entrées</Button></div>
      <div className="list">{files.map((f) => <div key={f.id} className="list-row"><span className="mono truncate grow">{f.path}</span><span className="muted">{bytes(f.size)}</span></div>)}</div>
    </div>
  );
}
