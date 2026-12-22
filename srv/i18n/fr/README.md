# hio_srv

Serveur HTTP de hio, fournit par défaut HTTP/1.1 et permet d'activer HTTP/2 et HTTP/3 via des fonctionnalités.

Les en-têtes de requête sont analysés sur place dans la fenêtre de lecture ; le routage et les middlewares sont combinés en types génériques au moment de la compilation ; les réponses prennent en charge le tamponnage en une seule passe et l'envoi progressif. Chaque connexion reste sur le cœur qui l'a acceptée ; le chemin de la requête ne contient ni `Arc`, ni verrou, ni objet `dyn`, ni future emballé.

## Caractéristiques principales

- Analyse des en-têtes de requête sans copie : les noms de champ et les valeurs sont des plages d'octets dans la fenêtre de lecture, sans conversion en `String` ; le balayage SIMD, la table des tokens RFC 9110 et le décodage chunked proviennent de `hio_http1`, partageant le même noyau de sécurité que le client.
- Prévention stricte du request smuggling : refus de la coexistence de `Content-Length` et `Transfer-Encoding`, des longueurs en double, des obs-fold et des caractères de contrôle, avec limitation de la taille des en-têtes et du nombre de champs.
- Prise en charge des corps de requête vides, des corps avec `Content-Length` et des corps avec `Transfer-Encoding: chunked`, tous décodés uniformément en `LocalBuf`.
- `H1Conn` peut lire le corps de la requête dans un `LocalBuf` ou le produire par blocs ; le chemin du `Router` collecte l'intégralité du corps avant la distribution, de sorte que la fonction de traitement reçoit toujours un contenu complet.
- Les réponses prennent en charge le tamponnage en une seule passe et l'envoi progressif par blocs ; le gestionnaire d'envoi progressif est `ChunkTx`.
- La compression des réponses est activée par défaut (`zstd` > `br` > `gzip`) ; HTTP/1.1, HTTP/2 et HTTP/3 partagent le même mécanisme de décision, réutilisent les encodeurs par cœur et ajoutent automatiquement `Vary: Accept-Encoding`, tout en affaiblissant les `ETag` forts. Les réponses en streaming sont vidées immédiatement.
- Le corps des requêtes portant un en-tête `Content-Encoding` est décodé par défaut, soumis à une fenêtre de 8 MiB et à la double limite définie par `SrvCfg::max_body_len`. En cas d'échec, les codes `415`, `413` ou `400` sont renvoyés respectivement.
- `StreamBody::deferred` et `ChunkTx::write_head` permettent de différer l'envoi des en-têtes de réponse ; le synchronisé `ChunkTx::release_head` est utilisé par les gardes `Drop` ; les deux permettent d'implémenter une barrière d'écriture des en-têtes au niveau supérieur.
- En cas d'échec de l'écriture sur la connexion, le canal est immédiatement fermé et l'envoi via `ChunkTx` échoue aussitôt. `ChunkTx::closed` permet de suspendre l'attente de la notification de fermeture du côté émetteur, afin d'annuler rapidement les tâches en amont.
- Enregistrez des rappels de fin de flux via `StreamBody::on_done` et `Response::on_stream_done` pour recevoir l'état final, le nombre d'octets écrits et le `StreamOutcome` lorsque le flux se termine normalement, est interrompu par le pair ou subit une erreur d'écriture. En cas de multiples enregistrements, ils s'exécutent en chaîne, dans l'ordre.
- Le serveur enregistre les événements de niveau connexion — poignée de main, dépassement du délai d'analyse des en-têtes, erreurs de segmentation du protocole — via la cible de journalisation `hio_srv::conn`.
- Le `Router` générique prend en charge `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` et `layer`.
- Fonctionnalité `tls` optionnelle, réalisant le handshake serveur via `hio_tls`.
- Fonctionnalité `h2` optionnelle, fournissant un serveur HTTP/2 : HPACK, flux multiplexés, contrôle de flux, analyse de `PRIORITY`, `PING`, `RST_STREAM` et `GOAWAY`.
- Fonctionnalité `h3` optionnelle, fournissant un serveur HTTP/3 via `hio_quic` : trames RFC 9114, QPACK RFC 9204, écoute double pile TCP/UDP sur le même port, ainsi que découverte `Alt-Svc`. Désactiver cette fonctionnalité empêche la compilation de tout code HTTP/3 ou QUIC.
- Les connexions TLS sont distribuées selon ALPN ; les connexions en clair détectent d'abord le préambule de connexion h2c, et les requêtes HTTP/1.1 sont transmises à l'analyseur HTTP/1.1 sans attendre ce préambule.
- Les réponses progressives HTTP/2 conservent `ChunkTx` et la barrière d'en-têtes différées, avec rétro-pression de contrôle de flux ; en cas de réinitialisation du flux par le pair, le traitement côté métier est immédiatement interrompu.
- Arrêt élégant via le verrou Ctrl+C/SIGTERM fourni par `hio_signal::ShutdownFlag` et `watch_ctrl_c`, en attendant que les connexions en cours se terminent dans la fenêtre de vidage.

## Utilisation

L'exemple suivant correspond à `examples/hello.rs`.

```rust
use hio::{Runtime, rt::current_net_core, signal::ShutdownFlag};
use hio_srv::{Response, Router, Server};

fn main() -> hio::IoResult<()> {
  let rt = Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { Response::ok("hello") })
      .get("/health", || async { Response::ok("ok") });
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .with_shutdown_flag(ShutdownFlag::new())
      .serve(app)
      .await
  })
}
```

Ce crate ne fournit que les méthodes explicites pilotées par réception `Server::on` et `Server::with_listener`. Les méthodes implicites `bind` et `with_ctrl_c`, qui récupèrent le runtime courant, sont fournies par la façade [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), afin d'éviter que le paquet de protocole ne dépende en retour de la façade.

## Interfaces

- `Router` : `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server` : `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg` : `new`, `with_qpack` ; les paramètres du point de terminaison QUIC et de la table QPACK pour `serve_h3`, la limite de connexions et les délais d'attente sont pris uniformément de `SrvCfg`.
- `Response` : `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg` : `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip` ; installé via `SrvCfg::with_compress`.
- `CompressLayer` : `new`, `with_cfg`, `with_stack` ; couche de stratégie de compression au niveau du routage, capable de remplacer la configuration de compression d'un sous-arbre ou d'associer une `CodecStack` statique composée de `Codec` personnalisés.
- `StreamBody`, `ChunkTx` et rappels de fin : `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed` ; avant l'envoi différé de l'en-tête, il est encore possible d'appeler `header`, `set_cookie` et `set_status`. À la fin du flux, le rappel reçoit `StreamDone` et `StreamOutcome`.
- `Layer` et `Service` : contrat des middlewares, enveloppant le service interne par valeur.
- `Ctx` : `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg` : limites des en-têtes et du corps des requêtes, connexions persistantes, délai d'attente pour chaque lecture, budget global pour les en-têtes, fenêtre de vidage, `with_max_stream_limit` et `with_compress` ; `with_head_timeout` définit le budget global `head_timeout`, qui encadre respectivement la poignée de main TLS, la détection HTTP/2 en clair, le préfixe post-poignée de main, ainsi que l'intervalle allant du premier octet d'en-tête à l'en-tête de requête complet. Pour HTTP/3, un en-tête de requête est également soumis à ce même budget. L'attente d'inactivité pour keep-alive sur une connexion établie reste soumise uniquement à `read_timeout`.
## Organisation des fichiers

- `src/server.rs` : liaison du `Server`, écoute, arrêt élégant et distribution des protocoles.
- `src/router.rs`, `src/layer.rs` : routage générique, correspondance des méthodes et couches de middlewares.
- `src/ctx.rs`, `src/body.rs` et `src/http.rs` : types communs tels que le contexte de requête, le corps de requête et la version HTTP.
- `src/compress.rs`, `src/compress_layer.rs` : prise de décision de compression, pool d'encodeurs et couche de stratégie au niveau du routage.
- `src/response.rs` et `src/write.rs` : réponse mise en tampon, `StreamBody`, `ChunkTx` et barrière d'écriture des en-têtes.
- `src/h1/` : connexion et vue des en-têtes HTTP/1.1 ; la grammaire de trames, la division des champs et le décodage chunked proviennent de `hio_http1`, tandis que `scan.rs` ne conserve que les spécialisations côté serveur.
- `src/h2/` : connexion HTTP/2 et table des flux ; `conn/` est découpé en dispatch, trames, cycle de vie, pompe et état.
- `src/h3/` : vue des en-têtes et coroutine d'écriture HTTP/3.

## Compression

La fonctionnalité `compress` est activée par défaut. Pour chaque réponse, un encodage est négocié côté serveur parmi `zstd`, `br` et `gzip`, selon `Accept-Encoding`. Les réponses inférieures à `min_len`, déjà encodées, partielles, de types médias déjà compressés ou marquées `no_compress` restent en clair. Dès qu'une réponse entre dans le processus de négociation de contenu (non désactivée, liste de préférences non vide, taille atteignant `min_len`, état et type média compatibles avec un encodage), l'en-tête `Vary: Accept-Encoding` est ajouté, que la requête ait ou non spécifié un encodage pris en charge par le serveur. Pour les réponses inférieures à `min_len`, les types médias non encodables, `no_compress` ou `disabled()`, ce champ n'est pas ajouté. Lors de la compression effective, les `ETag` forts sont affaiblis.

`CompressLayer` ne modifie que la stratégie d'un sous-arbre : `CompressCfg::disabled()` désactive la compression et supprime l'envoi de `Vary: Accept-Encoding` ; `min_len`, `pref_li` et les paramètres d'encodage remplacent la configuration du serveur. `with_stack` associe une `CodecStack` personnalisée ; cette couche négocie l'encodage correspondant et gère elle-même l'encodage des réponses en tampon et en streaming, tout en affaiblissant les `ETag` forts et en marquant la réponse. Si la réponse est déjà encodée lors de l'écriture en pipeline, elle est ignorée et ne subit pas de compression supplémentaire. Si le client n'accepte pas cet encodage et que la réponse reste en clair, `Vary: Accept-Encoding` est néanmoins ajouté. Les en-têtes différés peuvent encore voir leur état et leurs en-têtes modifiés avant leur envoi ; les encodages personnalisés les transmettent donc tels quels : aucun `Content-Encoding` ni `Vary` n'est ajouté, et les `ETag` ne sont pas affaiblis.

Les réponses en tampon sont entièrement compressées ; si le résultat n'est pas plus petit que l'original, ce dernier est conservé. Pour les réponses en streaming, chaque bloc reçu est immédiatement vidé du canal, passé à l'encodeur et écrit. Les petits blocs n'attendent pas que le tampon interne soit plein. Pour les flux avec en-têtes différés, une fois que l'ensemble du côté émetteur est fermé, les blocs sont regroupés en un seul et un `Content-Length` exact est écrit.

Le corps des requêtes portant un en-tête `Content-Encoding` est décodé avant d'atteindre `Ctx::body()`. Jusqu'à deux niveaux d'encodage sont acceptés et décodés dans l'ordre inverse. La fenêtre déclarée ne doit pas dépasser 8 MiB et le résultat du décodage ne doit pas excéder `SrvCfg::max_body_len`. Un encodage inconnu ou un imbriquage excessif renvoie `415` ; un dépassement de limite lors du décodage renvoie `413` ; un cadre endommagé renvoie `400`. En cas d'erreur sur HTTP/1.1, la connexion est fermée ; sur HTTP/2 et HTTP/3, seul le flux courant est réinitialisé.

## TLS

Lorsque la fonctionnalité `tls` est activée, transmettez `hio_tls::TlsAcceptor` à `Server::with_tls`. Si elle n'est pas activée, aucune dépendance TLS n'est introduite.

## HTTP/2

Activez la fonctionnalité `h2`. La construction par défaut n'inclut toujours que HTTP/1.1 ; aucune dépendance supplémentaire n'est ajoutée si la fonctionnalité n'est pas activée.

Les connexions TLS sont distribuées selon ALPN : la négociation de `h2` entraîne une connexion HTTP/2, celle de `http/1.1` ou l'absence de protocole négocié entraîne une connexion HTTP/1.1, tandis que les autres protocoles sont immédiatement fermés. Le serveur déclare la liste des protocoles pris en charge à l'aide de constantes intégrées :

```rust
// La configuration rustls côté serveur liste les protocoles ALPN pris en charge par ce service.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Les connexions en clair détectent le préambule de connexion HTTP/2 en comparant les octets un par un et s'arrêtent au premier octet non correspondant. Ainsi, une requête HTTP/1.1 courte est transmise au parseur HTTP/1.1 sans attendre les octets suivants ; les octets lus pendant cette détection sont rejoués tels quels à ce parseur.

Lorsqu'une fonction de traitement lit `Version::Http2` dans une requête HTTP/2, elle continue d'utiliser les mêmes `Ctx`, `Router`, `Response`, `StreamBody` et `ChunkTx`. La réponse mise en tampon est encodée en une trame `HEADERS` et des trames `DATA` soumises au contrôle de flux ; pour une réponse en flux, la barrière de retard des en-têtes est respectée avant l'envoi des en-têtes, puis chaque bloc de données est découpé en fonction de la taille des trames du pair et des fenêtres d'envoi au niveau connexion et flux. Si le pair envoie un `RST_STREAM`, le flux est immédiatement interrompu et le prochain appel à `ChunkTx::send` côté applicatif renvoie `StreamClosed`. `SrvCfg::with_max_stream_limit` définit la limite maximale de flux simultanés annoncée aux clients.

Lors de l'arrêt, la connexion envoie un `GOAWAY` indiquant le premier numéro de flux refusé, refuse les nouveaux flux et attend la fin des flux déjà acceptés. La connexion est fermée une fois la table des flux vidée ou le délai d'expiration des fenêtres atteint.

## HTTP/3

Activez la fonctionnalité `h3` pour intégrer la couche de transport QUIC et la pile HTTP/3 ; si elle n'est pas activée, aucun code HTTP/3 ou QUIC n'est inclus dans la construction.

`Server::serve_h3` lie un socket UDP sur la même adresse que l'écouteur TCP et pilote simultanément les deux transports. Les connexions HTTP/1.1 et HTTP/2 passent par TCP, les connexions QUIC passent par UDP et sont converties en flux de requêtes HTTP/3. Les deux transports partagent le même `Router`, le même interrupteur d'arrêt, ainsi que les mêmes `Ctx`, `Response`, `StreamBody` et `ChunkTx` : lorsque la fonction de traitement lit `Version::Http3`, le reste du comportement est strictement identique à celui de HTTP/1.1 et HTTP/2. Le retard des en-têtes de réponse et le corps de réponse en flux conservent la même barrière d'écriture des en-têtes et la même sémantique d'annulation.

À la fin de chaque boucle, `serve_h3` arrête les autres transports et renvoie l'erreur ayant provoqué la fin. Un arrêt normal ou l'achèvement du vidage QUIC renvoie `Ok`.

La configuration TLS de QUIC doit impérativement inclure `hio_h3::ALPN_H3`. Une fois le point de terminaison connu via `Alt-Svc`, le client se connecte en UDP sur le même port.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` et `Response::with_alt_svc` ajoutent `Alt-Svc: h3=":PORT"; ma=86400` aux réponses HTTP/1.1, HTTP/2 et HTTP/3. Si la réponse contient déjà un champ `alt-svc`, sa valeur d'origine est conservée ; si le port est 0, l'en-tête est ignoré. Si un proxy inverse termine QUIC, il suffit de transmettre le port du proxy.

Lorsqu'un client envoie `STOP_SENDING` sur un flux de réponse, la coroutine d'écriture HTTP/3 est immédiatement réveillée. Celle-ci abandonne le récepteur du corps de réponse, et le prochain appel à `ChunkTx::send` côté applicatif renvoie alors `StreamClosed` ; le générateur de RPC en flux n'a ainsi pas à attendre une requête qui ne se terminera jamais.

Lors d'un redémarrage à chaud, le point de terminaison QUIC inclut le numéro de génération et le numéro de cœur dans le DCID émis par le serveur. Le programme eBPF `SK_REUSEPORT` renvoie les paquets à en-tête court de l'ancienne génération au socket détenant leur clé, tandis que les nouveaux paquets Initial suivent la génération actuelle. Une fois l'interrupteur d'arrêt déclenché, l'ancien point de terminaison envoie un `GOAWAY` avec le premier numéro de flux refusé, refuse les nouvelles requêtes, continue de servir tous les flux déjà acceptés, puis quitte une fois le point de terminaison vidé.
