import { useEffect, useState } from "react";
import { api, errorMessage } from "../lib/api";
import { relTime } from "../lib/format";
import { toast, toastError } from "../stores/app";
import { Badge, Button, Callout, Field, Switch } from "./ui";
import type { IntegrationView } from "../bindings/IntegrationView";
import type { ArrOptions } from "../bindings/ArrOptions";

/** Configuration card for one integration: enable, URL, credentials, connection test. */
export function IntegrationCard({ view, onSaved }: { view: IntegrationView; onSaved?: (v: IntegrationView) => void }) {
  const [v, setV] = useState(view);
  const [secret, setSecret] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState<"save" | "test" | null>(null);
  const [test, setTest] = useState<{ ok: boolean; message: string } | null>(view.status !== "unknown" ? { ok: view.status === "ok", message: view.message } : null);
  const [arr, setArr] = useState<ArrOptions | null>(null);
  useEffect(() => setV(view), [view]);

  const extra = (v.extra ?? {}) as Record<string, unknown>;
  const setExtra = (k: string, val: unknown) => setV({ ...v, extra: { ...extra, [k]: val } as IntegrationView["extra"] });

  const save = async (silent = false) => {
    setBusy("save");
    try {
      const saved = await api.integrations.save({
        id: v.id,
        enabled: v.enabled,
        url: v.url,
        username: v.username,
        extra: v.extra,
        secret: secret ? secret : null,
        password: password ? password : null,
      });
      setSecret("");
      setPassword("");
      setV(saved);
      onSaved?.(saved);
      if (!silent) toast({ kind: "success", title: `${v.name} enregistré` });
      return true;
    } catch (e) {
      toastError(`${v.name} : enregistrement impossible`, e);
      return false;
    } finally {
      setBusy(null);
    }
  };

  const runTest = async () => {
    if (!(await save(true))) return;
    setBusy("test");
    try {
      const r = await api.integrations.test(v.id);
      setTest(r);
      if (r.ok && (v.id === "sonarr" || v.id === "radarr")) setArr(await api.integrations.arrOptions(v.id).catch(() => null));
    } catch (e) {
      setTest({ ok: false, message: errorMessage(e) });
    } finally {
      setBusy(null);
    }
  };

  const forget = async (which: "secret" | "password") => {
    try {
      const saved = await api.integrations.save({ id: v.id, enabled: v.enabled, url: v.url, username: v.username, extra: v.extra, secret: which === "secret" ? "" : null, password: which === "password" ? "" : null });
      setV(saved);
    } catch (e) {
      toastError("Suppression du secret", e);
    }
  };

  return (
    <div className="card col gap-14">
      <div className="row">
        <div className="grow">
          <div className="row gap-6">
            <span className="card-title">{v.name}</span>
            {test ? <Badge tone={test.ok ? "ok" : "err"}><span className="dot" />{test.ok ? "Connecté" : "Erreur"}</Badge> : <Badge>Non testé</Badge>}
          </div>
          <div className="muted" style={{ fontSize: 12.5, marginTop: 4 }}>{v.description}</div>
        </div>
        {v.id !== "tmdb" && <Switch checked={v.enabled} onChange={(enabled) => setV({ ...v, enabled })} label={`Activer ${v.name}`} />}
      </div>

      {(v.enabled || v.id === "tmdb") && (
        <>
          <div className="grid-2">
            {v.needsUrl && (
              <Field label="Adresse" hint={`Par défaut : ${v.defaultUrl}`}>
                <input className="input" value={v.url} onChange={(e) => setV({ ...v, url: e.target.value })} placeholder={v.defaultUrl} />
              </Field>
            )}
            {v.secretLabel && (
              <Field label={v.secretLabel} hint={v.hasSecret ? "Enregistré dans le coffre-fort Windows. Laissez vide pour conserver." : "Stocké dans le coffre-fort Windows."}>
                <div className="row gap-6">
                  <input className="input" type="password" value={secret} onChange={(e) => setSecret(e.target.value)} placeholder={v.hasSecret ? "••••••••••••" : "Collez la clé"} autoComplete="off" />
                  {v.hasSecret && <Button size="sm" variant="ghost" onClick={() => forget("secret")}>Oublier</Button>}
                </div>
              </Field>
            )}
            {v.needsUsername && (
              <Field label="Identifiant">
                <input className="input" value={v.username} onChange={(e) => setV({ ...v, username: e.target.value })} autoComplete="off" />
              </Field>
            )}
            {v.needsPassword && (
              <Field label="Mot de passe" hint={v.hasPassword ? "Enregistré dans le coffre-fort Windows. Laissez vide pour conserver." : undefined}>
                <div className="row gap-6">
                  <input className="input" type="password" value={password} onChange={(e) => setPassword(e.target.value)} placeholder={v.hasPassword ? "••••••••" : ""} autoComplete="off" />
                  {v.hasPassword && <Button size="sm" variant="ghost" onClick={() => forget("password")}>Oublier</Button>}
                </div>
              </Field>
            )}
          </div>

          {(v.id === "sonarr" || v.id === "radarr") && arr && (
            <div className="grid-2">
              <Field label="Profil de qualité">
                <select className="select" value={String(extra.qualityProfileId ?? "")} onChange={(e) => setExtra("qualityProfileId", e.target.value ? Number(e.target.value) : null)}>
                  <option value="">Premier disponible</option>
                  {arr.qualityProfiles.map((q) => <option key={q.id} value={q.id}>{q.name}</option>)}
                </select>
              </Field>
              <Field label="Dossier racine">
                <select className="select" value={String(extra.rootFolderPath ?? "")} onChange={(e) => setExtra("rootFolderPath", e.target.value || null)}>
                  <option value="">Premier disponible</option>
                  {arr.rootFolders.map((r) => <option key={r.id} value={r.path}>{r.path}</option>)}
                </select>
              </Field>
            </div>
          )}

          <div className="hint">{v.help}</div>
          {test && <Callout tone={test.ok ? "info" : "err"}>{test.message}{view.lastChecked ? <span className="muted"> · {relTime(view.lastChecked)}</span> : null}</Callout>}
        </>
      )}

      <div className="row">
        <div className="spacer" />
        <Button onClick={() => save()} loading={busy === "save"}>Enregistrer</Button>
        {(v.enabled || v.id === "tmdb") && <Button variant="primary" onClick={runTest} loading={busy === "test"}>Tester la connexion</Button>}
      </div>
    </div>
  );
}
