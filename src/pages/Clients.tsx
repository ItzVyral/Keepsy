import { api } from "../lib/api";
import { useAsync } from "../lib/hooks";
import { Callout, Page, Skeleton } from "../components/ui";
import { IntegrationCard } from "../components/IntegrationCard";

export default function Clients() {
  const integ = useAsync(() => api.integrations.list(), []);
  const status = useAsync(() => api.downloads.clientStatus(), []);
  return (
    <Page title="Clients de téléchargement" sub="Keepsy envoie les sources à votre client, puis suit leur progression en temps réel">
      <div className="col gap-20">
        {status.data && <Callout tone={status.data.connected ? "info" : status.data.configured ? "err" : "warn"}>{status.data.connected ? `Client connecté : ${status.data.message}` : status.data.message}</Callout>}
        {integ.loading && <Skeleton h={160} />}
        {integ.data?.filter((i) => i.category === "clients").map((i) => <IntegrationCard key={i.id} view={i} onSaved={() => { integ.reload(true); status.reload(true); }} />)}
        <Callout>
          Clients pris en charge : <b>qBittorrent</b> (4.1 et plus, 5.x inclus) via son interface Web. Sonarr et Radarr peuvent gérer leurs propres clients :
          configurez-les dans Paramètres › Intégrations pour leur confier un titre en un clic.
        </Callout>
      </div>
    </Page>
  );
}
