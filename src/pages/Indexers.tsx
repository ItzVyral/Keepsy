import { useMemo, useState } from "react";
import { api, errorMessage } from "../lib/api";
import { useAsync, useDebounced } from "../lib/hooks";
import { confirmDialog, toast, toastError } from "../stores/app";
import { Badge, Button, Callout, Empty, ErrorState, Field, Modal, ModalHead, Page, Segmented, Skeleton, Switch, Tabs } from "../components/ui";
import { IntegrationCard } from "../components/IntegrationCard";
import * as I from "../components/icons";
import type { IndexerDefinition } from "../bindings/IndexerDefinition";

const PRIVACY: Record<string, string> = { public: "Public", semiPrivate: "Semi-privé", private: "Privé" };
const LANG_LABEL: Record<string, string> = { fr: "Français", en: "Anglais", es: "Espagnol", de: "Allemand", it: "Italien", ru: "Russe", pt: "Portugais", ja: "Japonais", zh: "Chinois", ko: "Coréen", pl: "Polonais", nl: "Néerlandais", tr: "Turc", hu: "Hongrois", uk: "Ukrainien", cs: "Tchèque", sv: "Suédois" };
const langOf = (l: string) => l.split("-")[0].toLowerCase();

export default function Indexers() {
  const integ = useAsync(() => api.integrations.list(), []);
  const prowlarr = integ.data?.find((i) => i.id === "prowlarr");
  const enabled = !!prowlarr?.enabled;
  const [tab, setTab] = useState<"mine" | "catalog">("mine");
  const list = useAsync(() => (enabled ? api.releases.indexers() : Promise.resolve(null)), [enabled]);

  return (
    <Page title="Indexeurs" sub="Les sources où Keepsy cherche, gérées par Prowlarr. Ajoutez-les ici en deux clics.">
      <div className="col gap-20">
        {integ.loading && <Skeleton h={120} />}
        {prowlarr && !enabled && <IntegrationCard view={prowlarr} onSaved={() => integ.reload(true)} />}
        {enabled && (
          <>
            <Tabs
              id="idx"
              value={tab}
              onChange={setTab}
              tabs={[
                { value: "mine", label: "Mes indexeurs", count: list.data?.indexers.length },
                { value: "catalog", label: "Ajouter des indexeurs" },
              ]}
            />
            {tab === "mine" && <MyIndexers list={list} onAdd={() => setTab("catalog")} />}
            {tab === "catalog" && <Catalog installed={list.data?.indexers.map((i) => i.name) ?? []} onAdded={() => list.reload(true)} />}
          </>
        )}
      </div>
    </Page>
  );
}

/* ------------------------------------------------------------------ installed */

function MyIndexers({ list, onAdd }: { list: ReturnType<typeof useAsync<Awaited<ReturnType<typeof api.releases.indexers>> | null>>; onAdd: () => void }) {
  const [busy, setBusy] = useState<number | null>(null);
  const [testing, setTesting] = useState(false);

  const test = async (id: number, name: string) => {
    setBusy(id);
    try {
      await api.releases.testIndexer(id);
      toast({ kind: "success", title: `${name} répond correctement` });
    } catch (e) {
      toastError(name, e);
    } finally {
      setBusy(null);
    }
  };
  const remove = async (id: number, name: string) => {
    if (!(await confirmDialog({ title: `Retirer ${name} ?`, message: "L'indexeur sera supprimé de Prowlarr. Vous pourrez le rajouter depuis le catalogue.", confirmLabel: "Retirer", danger: true }))) return;
    try {
      await api.releases.removeIndexer(id);
      list.reload(true);
    } catch (e) {
      toastError("Suppression", e);
    }
  };
  const testAll = async () => {
    setTesting(true);
    try {
      await api.releases.testIndexers();
      toast({ kind: "success", title: "Tous les indexeurs ont été testés" });
      list.reload(true);
    } catch (e) {
      toastError("Test des indexeurs", e);
    } finally {
      setTesting(false);
    }
  };

  if (list.error) return <ErrorState message={list.error} onRetry={() => list.reload()} />;
  if (list.loading || !list.data) return <Skeleton h={120} />;
  if (!list.data.indexers.length) {
    return (
      <Empty title="Aucun indexeur" action={<Button variant="primary" icon={<I.IconAdd size={16} />} onClick={onAdd}>Ajouter des indexeurs</Button>}>
        Sans indexeur, Keepsy ne peut trouver aucune source. Choisissez-en dans le catalogue de Prowlarr.
      </Empty>
    );
  }
  return (
    <div className="col gap-14">
      <div className="row">
        <Button icon={<I.IconAdd size={15} />} variant="primary" onClick={onAdd}>Ajouter</Button>
        <Button icon={<I.IconRefresh size={15} />} loading={testing} onClick={testAll}>Tester tous</Button>
      </div>
      <div className="list">
        {list.data.indexers.map((ix) => {
          const st = list.data!.statuses.find((s) => s.indexerId === ix.id);
          const failing = !!st?.disabledTill && Date.parse(st.disabledTill) > Date.now();
          return (
            <div key={ix.id} className="list-row">
              <I.IconServer size={20} />
              <div className="grow">
                <b>{ix.name}</b>
                <div className="muted" style={{ fontSize: 12 }}>{[ix.protocol, PRIVACY[ix.privacy] ?? ix.privacy, ix.language].filter(Boolean).join(" · ")}</div>
              </div>
              {failing ? <Badge tone="err">En échec</Badge> : ix.enable ? <Badge tone="ok">Actif</Badge> : <Badge>Désactivé</Badge>}
              <Button size="sm" variant="ghost" loading={busy === ix.id} onClick={() => test(ix.id, ix.name)}>Tester</Button>
              <Button size="sm" variant="ghost" iconOnly icon={<I.IconTrash size={15} />} onClick={() => remove(ix.id, ix.name)} aria-label={`Retirer ${ix.name}`} />
            </div>
          );
        })}
      </div>
    </div>
  );
}

/* ------------------------------------------------------------------ catalogue */

function Catalog({ installed, onAdded }: { installed: string[]; onAdded: () => void }) {
  const { data, error, loading, reload } = useAsync(() => api.releases.catalog(), []);
  const [q, setQ] = useState("");
  const dq = useDebounced(q, 150);
  const [privacy, setPrivacy] = useState<"all" | "public" | "semiPrivate" | "private">("all");
  const [lang, setLang] = useState("");
  const [content, setContent] = useState<"all" | "Movies" | "TV" | "anime">("all");
  const [protocol, setProtocol] = useState<"torrent" | "usenet" | "all">("torrent");
  const [picked, setPicked] = useState<IndexerDefinition | null>(null);

  const langs = useMemo(() => {
    const s = new Set((data ?? []).map((d) => langOf(d.language)).filter(Boolean));
    return [...s].sort((a, b) => (LANG_LABEL[a] ?? a).localeCompare(LANG_LABEL[b] ?? b));
  }, [data]);

  const rows = useMemo(() => {
    const ql = dq.trim().toLowerCase();
    return (data ?? []).filter(
      (d) =>
        (!ql || d.name.toLowerCase().includes(ql) || d.description.toLowerCase().includes(ql)) &&
        (privacy === "all" || d.privacy === privacy) &&
        (protocol === "all" || d.protocol === protocol) &&
        (!lang || langOf(d.language) === lang) &&
        (content === "all" || (content === "anime" ? d.hasAnime : d.categories.includes(content))),
    );
  }, [data, dq, privacy, lang, content, protocol]);

  return (
    <div className="col gap-14">
      <Callout>
        Le choix des indexeurs vous appartient : vous êtes seul responsable des sources que vous ajoutez et des contenus que vous téléchargez. Respectez les lois de votre pays et les droits des ayants droit.
      </Callout>
      <div className="row wrap">
        <div className="input-icon" style={{ width: 260 }}>
          <I.IconSearch size={16} />
          <input className="input" placeholder="Rechercher un indexeur…" value={q} onChange={(e) => setQ(e.target.value)} autoFocus />
        </div>
        <Segmented id="priv" value={privacy} onChange={setPrivacy} options={[{ value: "all", label: "Tous" }, { value: "public", label: "Publics" }, { value: "semiPrivate", label: "Semi-privés" }, { value: "private", label: "Privés" }]} />
        <Segmented id="cont" value={content} onChange={setContent} options={[{ value: "all", label: "Tout" }, { value: "Movies", label: "Films" }, { value: "TV", label: "Séries" }, { value: "anime", label: "Animés" }]} />
        <select className="select" style={{ width: 160 }} value={lang} onChange={(e) => setLang(e.target.value)} aria-label="Langue">
          <option value="">Toutes langues</option>
          {langs.map((l) => <option key={l} value={l}>{LANG_LABEL[l] ?? l.toUpperCase()}</option>)}
        </select>
        <select className="select" style={{ width: 130 }} value={protocol} onChange={(e) => setProtocol(e.target.value as "torrent")} aria-label="Protocole">
          <option value="torrent">Torrent</option>
          <option value="usenet">Usenet</option>
          <option value="all">Tous</option>
        </select>
        <div className="spacer" />
        <Button size="sm" variant="ghost" icon={<I.IconRefresh size={14} />} onClick={() => api.releases.catalog(true).then(() => reload(true))}>Actualiser</Button>
      </div>
      {error && <ErrorState message={error} onRetry={() => reload()} />}
      {loading && <Skeleton h={300} r={14} />}
      {data && <div className="muted" style={{ fontSize: 12.5 }}>{rows.length} indexeur(s) sur {data.length}</div>}
      {data && rows.length === 0 && <Empty title="Aucun indexeur ne correspond">Modifiez la recherche ou les filtres.</Empty>}
      {rows.length > 0 && (
        <div className="list">
          {rows.slice(0, 200).map((d) => {
            const has = installed.includes(d.name);
            const needsCreds = d.fields.some((f) => f.required);
            return (
              <div key={d.key} className="list-row">
                <div className="grow" style={{ minWidth: 0 }}>
                  <div className="row gap-6">
                    <b>{d.name}</b>
                    <Badge tone={d.privacy === "public" ? undefined : "warn"}>{PRIVACY[d.privacy] ?? d.privacy}</Badge>
                    {d.language && <Badge tone="outline">{LANG_LABEL[langOf(d.language)] ?? d.language}</Badge>}
                    {d.hasAnime && <Badge tone="outline">Animés</Badge>}
                  </div>
                  <div className="muted truncate" style={{ fontSize: 12.5, marginTop: 2 }}>{d.description || d.url}</div>
                </div>
                {has ? (
                  <Badge tone="ok"><I.IconCheck size={11} /> Ajouté</Badge>
                ) : (
                  <Button size="sm" variant={needsCreds ? "default" : "primary"} icon={<I.IconAdd size={14} />} onClick={() => setPicked(d)}>
                    {needsCreds ? "Configurer" : "Ajouter"}
                  </Button>
                )}
              </div>
            );
          })}
        </div>
      )}
      {rows.length > 200 && <div className="hint">Seuls les 200 premiers sont affichés : affinez la recherche.</div>}
      <AddModal def={picked} onClose={() => setPicked(null)} onAdded={() => { setPicked(null); onAdded(); }} />
    </div>
  );
}

function AddModal({ def, onClose, onAdded }: { def: IndexerDefinition | null; onClose: () => void; onAdded: () => void }) {
  const [values, setValues] = useState<Record<string, unknown>>({});
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  useMemo(() => {
    setErr(null);
    setValues(def ? Object.fromEntries(def.fields.map((f) => [f.name, f.value])) : {});
  }, [def]);
  if (!def) return <Modal open={false} onClose={onClose}>{null}</Modal>;

  const missing = def.fields.filter((f) => f.required && !String(values[f.name] ?? "").trim());
  const add = async () => {
    setBusy(true);
    setErr(null);
    try {
      await api.releases.addIndexer(def.key, values);
      toast({ kind: "success", title: `${def.name} ajouté`, message: "Prowlarr l'a testé avec succès." });
      onAdded();
    } catch (e) {
      setErr(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal open onClose={() => !busy && onClose()} label={`Ajouter ${def.name}`}>
      <ModalHead title={`Ajouter ${def.name}`} sub={[PRIVACY[def.privacy] ?? def.privacy, def.language, def.categories.join(", ")].filter(Boolean).join(" · ")} onClose={() => !busy && onClose()} />
      <div className="col gap-14">
        {def.description && <p className="muted" style={{ lineHeight: 1.5 }}>{def.description}</p>}
        {def.fields.map((f) => (
          <Field key={f.name} label={<>{f.label}{f.required && <span style={{ color: "var(--accent)" }}> *</span>}</>} hint={f.help ?? undefined}>
            {f.kind === "checkbox" ? (
              <Switch checked={!!values[f.name]} onChange={(v) => setValues({ ...values, [f.name]: v })} label={f.label} />
            ) : f.kind === "select" && f.options.length ? (
              <select className="select" value={JSON.stringify(values[f.name] ?? null)} onChange={(e) => setValues({ ...values, [f.name]: JSON.parse(e.target.value) })}>
                {f.options.map((o) => <option key={JSON.stringify(o.value)} value={JSON.stringify(o.value)}>{o.name}</option>)}
              </select>
            ) : (
              <input
                className="input"
                type={f.kind === "password" ? "password" : f.kind === "number" ? "number" : "text"}
                value={String(values[f.name] ?? "")}
                onChange={(e) => setValues({ ...values, [f.name]: f.kind === "number" ? (e.target.value === "" ? null : Number(e.target.value)) : e.target.value })}
                autoComplete="off"
              />
            )}
          </Field>
        ))}
        {def.privacy !== "public" && <div className="hint">Les identifiants sont envoyés à Prowlarr, qui les conserve. Keepsy ne les stocke pas.</div>}
        {err && <Callout tone="err">{err}</Callout>}
      </div>
      <div className="modal-foot">
        <Button onClick={onClose} disabled={busy}>Annuler</Button>
        <Button variant="primary" onClick={add} loading={busy} disabled={missing.length > 0}>Ajouter et tester</Button>
      </div>
    </Modal>
  );
}
