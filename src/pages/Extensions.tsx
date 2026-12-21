import { api } from "../lib/api";
import { useAsync } from "../lib/hooks";
import { toastError, useApp } from "../stores/app";
import { Badge, Button, Page, Skeleton, Switch } from "../components/ui";
import * as I from "../components/icons";

const CAT: Record<string, string> = { metadata: "Métadonnées", indexers: "Indexeurs", clients: "Client", automation: "Automatisation", subtitles: "Sous-titres", servers: "Serveur multimédia" };

/** Keepsy's extension modules = its integrations. Enabling one here is the same as in Settings. */
export default function Extensions() {
  const { data, loading, reload } = useAsync(() => api.integrations.list(), []);
  const go = useApp((s) => s.go);
  const toggle = async (id: string, enabled: boolean) => {
    const v = data?.find((x) => x.id === id);
    if (!v) return;
    try {
      await api.integrations.save({ id, enabled, url: v.url, username: v.username, extra: v.extra, secret: null, password: null });
      reload(true);
    } catch (e) {
      toastError("Extension", e);
    }
  };
  return (
    <Page title="Extensions" sub="Les modules qui connectent Keepsy à vos services. Activez-les puis configurez-les dans Paramètres › Intégrations.">
      {loading && <Skeleton h={300} />}
      <div className="grid-3">
        {data?.map((x) => (
          <div key={x.id} className="card col gap-14">
            <div className="row">
              <div className="grow">
                <div className="card-title">{x.name}</div>
                <Badge tone="outline">{CAT[x.category] ?? x.category}</Badge>
              </div>
              {x.id === "tmdb" ? <Badge tone="accent">Essentiel</Badge> : <Switch checked={x.enabled} onChange={(v) => toggle(x.id, v)} label={x.name} />}
            </div>
            <div className="muted grow" style={{ fontSize: 13, lineHeight: 1.5 }}>{x.description}</div>
            <div className="row">
              {x.status === "ok" ? <Badge tone="ok"><span className="dot" /> Connecté</Badge> : x.status === "error" ? <Badge tone="err"><span className="dot" /> Erreur</Badge> : <Badge>Non testé</Badge>}
              <div className="spacer" />
              <Button size="sm" variant="ghost" icon={<I.IconSettings size={14} />} onClick={() => go("settings", { tab: "integrations" })}>Configurer</Button>
            </div>
          </div>
        ))}
      </div>
    </Page>
  );
}
