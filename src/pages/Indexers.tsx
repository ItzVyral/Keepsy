import { useState } from "react";
import { api } from "../lib/api";
import { useAsync } from "../lib/hooks";
import { toast, toastError } from "../stores/app";
import { Badge, Button, Empty, ErrorState, Page, Skeleton } from "../components/ui";
import { IntegrationCard } from "../components/IntegrationCard";
import * as I from "../components/icons";

export default function Indexers() {
  const integ = useAsync(() => api.integrations.list(), []);
  const prowlarr = integ.data?.find((i) => i.id === "prowlarr");
  const enabled = !!prowlarr?.enabled;
  const list = useAsync(() => (enabled ? api.releases.indexers() : Promise.resolve(null)), [enabled]);
  const [testing, setTesting] = useState(false);

  const testAll = async () => {
    setTesting(true);
    try {
      await api.releases.testIndexers();
      toast({ kind: "success", title: "Test des indexeurs lancé", message: "Les résultats sont visibles ci-dessous et dans Prowlarr." });
      list.reload(true);
    } catch (e) {
      toastError("Test des indexeurs", e);
    } finally {
      setTesting(false);
    }
  };

  return (
    <Page title="Indexeurs" sub="Vos sources sont gérées par Prowlarr. Keepsy les interroge pour trouver les versions disponibles." actions={enabled && <Button icon={<I.IconRefresh size={15} />} loading={testing} onClick={testAll}>Tester tous</Button>}>
      <div className="col gap-20">
        {prowlarr && <IntegrationCard view={prowlarr} onSaved={() => integ.reload(true)} />}
        {integ.loading && <Skeleton h={120} />}
        {enabled && (
          <section>
            <h2 style={{ fontSize: 19, marginBottom: 14 }}>Indexeurs configurés dans Prowlarr</h2>
            {list.error && <ErrorState message={list.error} onRetry={() => list.reload()} />}
            {list.loading && <Skeleton h={120} />}
            {list.data && !list.data.indexers.length && <Empty title="Aucun indexeur">Ajoutez des indexeurs dans Prowlarr (Indexers › Add Indexer).</Empty>}
            {list.data && list.data.indexers.length > 0 && (
              <div className="list">
                {list.data.indexers.map((ix) => {
                  const st = list.data!.statuses.find((s) => s.indexerId === ix.id);
                  const failing = !!st?.disabledTill && Date.parse(st.disabledTill) > Date.now();
                  return (
                    <div key={ix.id} className="list-row">
                      <I.IconServer size={20} />
                      <div className="grow">
                        <b>{ix.name}</b>
                        <div className="muted" style={{ fontSize: 12 }}>{[ix.protocol, ix.privacy, ix.language].filter(Boolean).join(" · ")}</div>
                      </div>
                      <Badge>Priorité {ix.priority}</Badge>
                      {failing ? <Badge tone="err">En échec</Badge> : ix.enable ? <Badge tone="ok">Actif</Badge> : <Badge>Désactivé</Badge>}
                    </div>
                  );
                })}
              </div>
            )}
          </section>
        )}
      </div>
    </Page>
  );
}
