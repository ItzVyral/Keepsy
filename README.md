# Keepsy

Service auto-hébergé compatible FlareSolverr API v1, moteur Camoufox sous Xvfb, pool de contextes isolés, cache de clearance, sessions chiffrées, métriques Prometheus.

## Install

```sh
docker buildx build --platform linux/amd64,linux/arm64 -t keepsy:local --load .
docker compose up -d
curl -s http://127.0.0.1:8191/health
```

Sans Docker :

```sh
pip install -r requirements.txt
camoufox fetch
patchright install chromium
KEEPSY_CONFIG=./config.yaml xvfb-run -a python -m keepsy
```

Dry-run (aucun JS, aucun navigateur) :

```sh
KEEPSY_DRY_RUN=1 docker compose up -d
```

## Variables

| Env | Clé YAML | Défaut | Rôle |
|---|---|---|---|
| `KEEPSY_CONFIG` | — | `config.yaml` | Chemin du YAML |
| `KEEPSY_CONFIG_OVERRIDES` | — | — | JSON de surcharge arbitraire, ex. `{"pool":{"size":8}}` |
| `KEEPSY_HOST` | `server.host` | `0.0.0.0` | Bind |
| `KEEPSY_PORT` | `server.port` | `8191` | Port |
| `KEEPSY_VERSION` | `server.version` | `3.3.24-keepsy` | Champ `version` des réponses |
| `KEEPSY_ENGINE` | `browser.engine` | `camoufox` | `camoufox` ou `patchright` |
| `KEEPSY_HEADLESS` | `browser.headless` | `false` | Laisser `false` sous Xvfb |
| `KEEPSY_EXECUTABLE_PATH` | `browser.executable_path` | `""` | Binaire alternatif |
| `KEEPSY_LAUNCH_PROXY` | `browser.launch_proxy` | `""` | Proxy au lancement (patchright) |
| `KEEPSY_POOL_SIZE` | `pool.size` | `4` | Contextes parallèles |
| `KEEPSY_POOL_MAX_REQUESTS` | `pool.max_requests` | `25` | Recyclage après N requêtes |
| `KEEPSY_POOL_MAX_MINUTES` | `pool.max_minutes` | `30` | Recyclage après T minutes |
| `KEEPSY_POOL_MAX_MEMORY_MB` | `pool.max_memory_mb` | `900` | Kill -9 au delà |
| `KEEPSY_HEALTH_INTERVAL` | `pool.health_interval_seconds` | `5` | Fréquence du superviseur |
| `KEEPSY_QUEUE_SIZE` | `pool.queue_size` | `256` | Profondeur de file |
| `KEEPSY_TIMEOUT_NAVIGATION` | `timeouts.navigation` | `25000` | ms |
| `KEEPSY_TIMEOUT_CHALLENGE` | `timeouts.challenge` | `45000` | ms |
| `KEEPSY_TIMEOUT_TOKEN` | `timeouts.token_wait` | `20000` | ms |
| `KEEPSY_TIMEOUT_SETTLE` | `timeouts.settle` | `1500` | ms |
| `KEEPSY_MAX_TIMEOUT` | `timeouts.max_default` | `180000` | Plafond `maxTimeout`, plus de blocage à 60 s |
| `KEEPSY_BLACKLIST` | `security.blacklist` | `[]` | JSON, ex. `["tracker.example"]` |
| `KEEPSY_MAX_RESPONSE_BYTES` | `security.max_response_bytes` | `12000000` | Troncature réponse |
| `KEEPSY_SESSION_TTL_MINUTES` | `sessions.ttl_minutes` | `60` | TTL |
| `KEEPSY_SESSION_PERSIST` | `sessions.persist` | `false` | Chiffrement Fernet |
| `KEEPSY_SESSION_PERSIST_PATH` | `sessions.persist_path` | `data/sessions.enc` | Fichier |
| `KEEPSY_SESSION_KEY` | `sessions.encryption_key_env` | générée | Clé Fernet ou passphrase |
| `KEEPSY_CACHE_ENABLED` | `cache.enabled` | `true` | Cache clearance |
| `KEEPSY_CACHE_MAX_ENTRIES` | `cache.max_entries` | `256` | LRU |
| `KEEPSY_CHALLENGE_ENABLED` | `challenge.enabled` | `true` | Résolution Turnstile |
| `KEEPSY_INTERACTIVE` | `challenge.interactive` | `true` | URL renvoyée si échec |
| `KEEPSY_USER_AGENTS` | `user_agents` | 3 Firefox | JSON de liste |
| `KEEPSY_PROXY` | `proxies.default` | `""` | `http://user:pass@host:port` |
| `KEEPSY_PROXY_POOL` | `proxies.pool` | `[]` | JSON de liste |
| `KEEPSY_DRY_RUN` | `dry_run` | `false` | HTTP nu, sans JS |
| `KEEPSY_LOG_LEVEL` | `logging.level` | `INFO` | — |
| `KEEPSY_METRICS` | `metrics.enabled` | `true` | — |
| `KEEPSY_ADMIN_TOKEN` | `admin.token` | `""` | Header `X-Admin-Token` |

Toute valeur YAML accepte `${VAR}` et `${VAR:defaut}`.

## Curl par cmd

```sh
curl -s -X POST http://127.0.0.1:8191/v1 -H 'Content-Type: application/json' \
  -d '{"cmd":"request.get","url":"https://example.org","maxTimeout":60000}'

curl -s -X POST http://127.0.0.1:8191/v1 -H 'Content-Type: application/json' \
  -d '{"cmd":"request.get","url":"https://example.org","returnOnlyCookies":true,"proxy":"http://user:pass@proxy:8080"}'

curl -s -X POST http://127.0.0.1:8191/v1 -H 'Content-Type: application/json' \
  -d '{"cmd":"request.post","url":"https://example.org/login","postData":"user=a&pass=b","session":"idx"}'

curl -s -X POST http://127.0.0.1:8191/v1 -H 'Content-Type: application/json' \
  -d '{"cmd":"sessions.create","session":"idx","session_ttl_minutes":120}'

curl -s -X POST http://127.0.0.1:8191/v1 -H 'Content-Type: application/json' \
  -d '{"cmd":"sessions.list"}'

curl -s -X POST http://127.0.0.1:8191/v1 -H 'Content-Type: application/json' \
  -d '{"cmd":"sessions.destroy","session":"idx"}'

curl -s -X POST http://127.0.0.1:8191/v1 -H 'X-Admin-Token: secret' \
  -H 'Content-Type: application/json' -d '{"domain":"example.org"}' \
  http://127.0.0.1:8191/admin/cache/purge
```

## Compatibilité v1

| Client | Champ / comportement | État |
|---|---|---|
| Prowlarr | `POST /v1`, `cmd=request.get`, `url`, `maxTimeout` | Identique |
| Prowlarr | `solution.url/status/cookies/userAgent/response` | Identique |
| Jackett | `cmd=request.post`, `postData` | Identique |
| Jackett | `returnOnlyCookies` | Identique, `response` vide |
| Sonarr/Radarr via Prowlarr | `session` | Identique, jar isolé |
| FlareSolverr | `sessions.create/list/destroy` | Identique |
| FlareSolverr | `proxy` par requête | Identique + priorité session |
| FlareSolverr | `status: error`, `message: Error: ...` | Identique |
| FlareSolverr | `version`, `timestamp` | Identique |
| FlareSolverr | Limite 60 s | Supprimée, `timeouts.max_default` |
| FlareSolverr | `session_ttl_minutes` | Identique |

Champs supplémentaires acceptés et ignorés par les clients v1 : `headers`, `user_agent`.

## Diagnostic par domaine

```sh
curl -s http://127.0.0.1:8191/metrics | grep keepsy_
curl -s http://127.0.0.1:8191/admin/workers
curl -s http://127.0.0.1:8191/admin/cache
```

| Symptôme | Métrique | Parade |
|---|---|---|
| `challenges{domain="x",outcome="failed"}` monte | Turnstile durci | `KEEPSY_TIMEOUT_CHALLENGE=90000`, `KEEPSY_INTERACTIVE=true`, ouvrir l'URL renvoyée |
| `status=403` après succès | `keepsy_requests_total{domain="x",result="http_error"}` | Le cache est invalidé automatiquement ; réduire `pool.max_requests`, changer UA |
| `p95` > 30 s | `keepsy_request_p95_seconds{domain="x"}` | Augmenter `pool.size`, réduire `timeouts.challenge` |
| `worker_restarts_total{reason="memory"}` | RSS | Baisser `pool.max_memory_mb` ou `pool.max_requests` |
| `worker_restarts_total{reason="stale"}` | Cœur bloqué | Kill -9 automatic déjà appliqué ; passer `engine=patchright` |
| `sessions` vides au reboot | `persist=false` | `KEEPSY_SESSION_PERSIST=true` + clé stable |
| Proxy différent selon requête | `admin/cache` | Clé `(domaine, proxy, UA)` séparée : aucun partage indirect |

Logs JSON sur stdout, chaque ligne porte `request_id`.

## Compromis assumés et points d'échec résiduels

| Point | Parade |
|---|---|
| Turnstile interactif / geste humain imposé | Mode interactif renvoie l'URL ; `challenge.max_clicks` et trajectoire bruitée augmentent le taux de passage |
| Camoufox patché peut être détecté par empreinte réseau | `proxy` par requête + UA cohérent + `geoip=false` ; fallback `patchright` configurable |
| `cf_clearance` lié au proxy et à l'UA | Clé de cache incluant les trois ; invalidation sur 403/503 |
| Cookie jar session partagé avec le cache | Fusion par `(name, domain, path)` ; priorité session |
| Contextes recyclés = cookies volatils | Persistance chiffrée des sessions et réinjection des cookies à chaque requête |
| Kill -9 d'un worker pendant une requête | `attempts=1` : requête automatiquement remise en file, sinon `Error: Worker crash` |
| `xvfb-run -a` alloue un display dynamique | `-nolisten tcp`, `/tmp/.X11-unix` en 1777, utilisateur non-root |
| Build dépend du réseau pour les binaires | `camoufox fetch` et `patchright install chromium` au build ; aucun appel réseau externe à l'exécution hors cible |
| Dry-run ne résout aucun challenge | `challenge_outcome=dry_run`, orientation vers le mode navigateur |
| Response tronquée à `max_response_bytes` | Valeur configurable ; au delà, texte suffixé `[truncated]` |
