import { useState } from "react";
import { api } from "../lib/api";
import { useAsync } from "../lib/hooks";
import { toastError, useApp } from "../stores/app";
import { Badge, Button, Page, Skeleton, Switch } from "../components/ui";
import { SetupModal } from "../components/SetupModal";
import * as I from "../components/icons";

const CAT: Record<string, string> = { metadata: "Métadonnées", indexers: "Indexeurs", clients: "Client", automation: "Automatisation", subtitles: "Sous-titres", servers: "Serveur multimédia" };

/**
 * Keepsy's extension modules = its integrations. Turning one on runs the
 * automatic setup: detect on this PC, install with winget if missing, configure, test.
 */
export default function Extensions() {
  const { data, loading, reload } = useAsync(() => Promise.all([api.integrations.list(), api.integrations.localStatus()]), []);
  const go = useApp((s) => s.go);
  const [setupId, setSetupId] = useState<string | null>(null);
  const [list, local] = data ?? [[], []];

  const toggle = async (id: string, enabled: boolean) => {
    const v = list.find((x) => x.id === id);
    if (!v) return;
    const loc = local.find((l) => l.id === id);
    if (enabled && loc?.local) {
      setSetupId(id);
      return;
    }
    try {
      await api.integrations.save({ id, enabled, url: v.url, username: v.username, extra: v.extra, secret: null, password: null });
      if (enabled && !loc?.local) go("settings", { tab: "integrations" });
      reload(true);
    } catch (e) {
      toastError("Extension", e);
    }
  };

  return (
    <Page title="Extensions" sub="Activez un module : Keepsy vérifie s'il est sur cet appareil, l'installe si besoin, puis le configure tout seul.">
      {loading && <Skeleton h={300} />}
      <div className="grid-3">
        {list.map((x) => {
          const loc = local.find((l) => l.id === x.id);
          return (
            <div key={x.id} className="card col gap-14">
              <div className="row">
                <div className="grow">
                  <div className="card-title">{x.name}</div>
                  <div className="row gap-6" style={{ marginTop: 6 }}>
                    <Badge tone="outline">{CAT[x.category] ?? x.category}</Badge>
                    {loc?.local ? (
                      loc.installed ? <Badge tone={loc.running ? "ok" : undefined}>{loc.running ? "En cours d'exécution" : "Installé"}</Badge> : <Badge tone="warn">Non installé</Badge>
                    ) : (
                      <Badge>En ligne</Badge>
                    )}
                  </div>
                </div>
                {x.id === "tmdb" ? <Badge tone="accent">Essentiel</Badge> : <Switch checked={x.enabled} onChange={(v) => toggle(x.id, v)} label={x.name} />}
              </div>
              <div className="muted grow" style={{ fontSize: 13, lineHeight: 1.5 }}>{x.description}</div>
              <div className="row">
                {x.status === "ok" ? <Badge tone="ok"><span className="dot" /> Connecté</Badge> : x.status === "error" ? <Badge tone="err"><span className="dot" /> Erreur</Badge> : <Badge>Non testé</Badge>}
                <div className="spacer" />
                {loc?.local && (
                  <Button size="sm" variant="ghost" icon={<I.IconMagic size={14} />} onClick={() => setSetupId(x.id)} title="Détecter, installer et configurer automatiquement">
                    Auto
                  </Button>
                )}
                <Button size="sm" variant="ghost" icon={<I.IconSettings size={14} />} onClick={() => go("settings", { tab: "integrations" })}>Configurer</Button>
              </div>
            </div>
          );
        })}
      </div>
      <SetupModal id={setupId} onClose={() => { setSetupId(null); reload(true); }} onDone={() => reload(true)} />
    </Page>
  );
}
