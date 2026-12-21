import { useState } from "react";
import { api } from "../lib/api";
import { useAsync, useDebounced, useInterval } from "../lib/hooks";
import { toastError } from "../stores/app";
import { Badge, Button, Empty, Page, Segmented, Switch } from "../components/ui";
import * as I from "../components/icons";

export default function Logs() {
  const [level, setLevel] = useState<"DEBUG" | "INFO" | "WARN" | "ERROR">("INFO");
  const [q, setQ] = useState("");
  const [live, setLive] = useState(true);
  const dq = useDebounced(q, 250);
  const { data, reload } = useAsync(() => api.logs.get(level, dq, 800), [level, dq]);
  useInterval(() => reload(true), live ? 2000 : null);
  const tone = (l: string) => (l === "ERROR" ? "err" : l === "WARN" ? "warn" : l === "INFO" ? "accent" : undefined);
  return (
    <Page
      title="Logs"
      sub="Journal structuré de Keepsy. Les clés et mots de passe sont masqués automatiquement."
      actions={
        <>
          <Button icon={<I.IconFolder size={15} />} onClick={() => api.logs.openFolder().catch((e) => toastError("Logs", e))}>Dossier des logs</Button>
          <Button icon={<I.IconTrash size={15} />} onClick={() => api.logs.clear().then(() => reload())}>Vider l'affichage</Button>
        </>
      }
    >
      <div className="row" style={{ marginBottom: 14 }}>
        <Segmented id="lvl" value={level} onChange={setLevel} options={[{ value: "DEBUG", label: "Debug" }, { value: "INFO", label: "Info" }, { value: "WARN", label: "Avert." }, { value: "ERROR", label: "Erreurs" }]} />
        <input className="input" style={{ width: 280 }} placeholder="Filtrer…" value={q} onChange={(e) => setQ(e.target.value)} />
        <div className="spacer" />
        <span className="muted" style={{ fontSize: 13 }}>Temps réel</span>
        <Switch checked={live} onChange={setLive} />
      </div>
      {data && !data.length && <Empty title="Aucune entrée">Rien à afficher pour ce niveau.</Empty>}
      {data && data.length > 0 && (
        <div className="card selectable" style={{ padding: 0, maxHeight: "calc(100vh - 260px)", overflow: "auto" }}>
          <table className="table">
            <tbody>
              {data.map((l, i) => (
                <tr key={i}>
                  <td className="mono muted nowrap" style={{ width: 90 }}>{new Date(l.ts).toLocaleTimeString("fr-FR")}</td>
                  <td style={{ width: 80 }}><Badge tone={tone(l.level)}>{l.level}</Badge></td>
                  <td className="mono muted nowrap" style={{ width: 200 }}>{l.target}</td>
                  <td className="mono" style={{ wordBreak: "break-word" }}>{l.message}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Page>
  );
}
