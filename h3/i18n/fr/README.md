# hio_h3

Implémentation d'HTTP/3 et de QPACK reposant sur la couche de transport [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Le crate implémente les trames, le flux de contrôle et les flux de requête bidirectionnels de la RFC 9114, ainsi que la table statique et la table dynamique bornée partagée par toutes les requêtes au sein d'une même connexion, conformément à la RFC 9204 QPACK. Chaque connexion n'occupe qu'une seule connexion QUIC ; tous les flux demeurent sur le cœur qui leur est attribué, et le chemin de traitement des requêtes ne contient ni `Arc`, ni verrou, ni objet `dyn`, ni future empaqueté.

## Évaluation des performances

Comparaison de bout en bout à l'aide du serveur double pile [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Exécuté localement, les valeurs affichées dans le terminal sont toutes des mesures réelles :

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Caractéristiques principales

- Implémentation des trames `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` et `MAX_PUSH_ID` de la RFC 9114.
- La première trame du flux de contrôle doit être `SETTINGS` ; les flux unidirectionnels clés en double sont rejetés, et les nouvelles requêtes sont refusées selon l'identifiant de flux indiqué dans `GOAWAY`.
- Le client ne déclare jamais `MAX_PUSH_ID` ; s'il reçoit un `PUSH_PROMISE` ou un flux de poussée, il ferme la connexion avec `H3_ID_ERROR` ; le serveur, lorsqu'il reçoit un `PUSH_PROMISE`, le refuse également avec `H3_FRAME_UNEXPECTED`.
- Les types de trames inconnus, les types de trames GREASE et les paramètres inconnus sont ignorés en toute sécurité ; les numéros de trame réservés par HTTP/2 sont refusés avec `H3_FRAME_UNEXPECTED`.
- Table statique QPACK, entiers de préfixe, chaînes Huffman partagées via [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), flux unidirectionnels d'encodeur et de décodeur, insertion dans la table dynamique, copie, élimination circulaire, confirmation de segment, annulation de flux et incrémentation du compteur d'insertion. Les noms et valeurs de champs longs non Huffman sont directement référencés dans le tampon de la trame HEADERS, sans copie champ par champ.
- Lorsque le compteur d'insertion requis pour les segments de champ n'est pas encore atteint, le système attend le flux d'encodeur distant ; dès que les entrées arrivent, elles sont immédiatement décodées, sous réserve de la limite déclarée de flux bloqués.
- L'encodeur fait progresser le compteur d'insertions reçues à chaque segment confirmé ; une fois ce compteur additionné à la fenêtre d'entrées de la table dynamique épuisé, il cesse d'insérer dans la table dynamique. `Required Insert Count` ne sera pas interprété par le pair comme une valeur de rebouclage.
- Les types de connexion serveur et client prennent en charge les en-têtes de requête, le corps de requête en flux, les en-têtes de fin, la réponse en flux et `GOAWAY`.
- Le serveur analyse séparément les en-têtes de chaque flux de requête ; un en-tête lent ne bloque pas les flux acceptés ultérieurement.
- Lorsqu'un corps de requête ou de réponse non entièrement lu est abandonné, un `STOP_SENDING` est envoyé à la contrepartie, libérant ainsi le flux et le quota de contrôle de flux de la connexion.
- `read_timeout` ne contraint que la négociation des flux unidirectionnels et chaque lecture d'un flux de requête ou de réponse ; les flux de contrôle et QPACK déjà établis peuvent rester silencieux pendant longtemps, il ne s'agit donc pas d'un délai d'inactivité de la connexion.
- `head_timeout` contraint la durée totale nécessaire pour lire un en-tête complet — y compris l'attente du premier octet — jusqu'à son décodage, incluant l'attente due au blocage QPACK ; un en-tête lent ou bloqué ne monopolise pas indéfiniment la tâche de traitement des en-têtes ; la lecture du corps reste uniquement soumise à `read_timeout`.
- Lors de l'écriture d'une réponse, l'attente du bloc suivant écoute simultanément le `STOP_SENDING` de la contrepartie ; si le flux est annulé, le producteur est immédiatement réveillé et quitte.
- Les en-têtes de requête sont validés conformément à la RFC 9114 : les noms d'en-tête doivent être en minuscules, les valeurs de champ ne doivent ni commencer ni se terminer par un espace (SP) ou une tabulation (HTAB), les pseudo-en-têtes doivent précéder les champs ordinaires, ils ne doivent pas être dupliqués, les champs « hop-by-hop » sont interdits, et `content-length` est vérifié.

## Utilisation

Un exemple complet et exécutable est disponible dans `examples/echo.rs` : il démarre un point de terminaison QUIC auto-signé, traite une requête et affiche la réponse.

Le serveur, une fois la négociation QUIC terminée :

```rust
use hio_h3::{H3ConnCfg, H3ServerConn, ResponseHead};

let mut h3 = H3ServerConn::accept(conn, H3ConnCfg::default()).await?;
while let Some(req) = h3.accept_request().await? {
  let (head, mut body, writer) = req.into_part();
  let data = body.read_all(1 << 20).await?;
  writer
    .write_head(ResponseHead::new(200), false)
    .await?;
  writer.write_chunk(&data, true).await?;
}
```

Le client :

```rust
use hio_h3::{H3ClientConn, H3ConnCfg, HeaderField, RequestHead};
use hio_buf::LocalBuf;

let h3 = H3ClientConn::connect(conn, H3ConnCfg::default()).await?;
let resp = h3
  .request(
    RequestHead {
      method: LocalBuf::from_static(b"POST"),
      scheme: Some(LocalBuf::from_static(b"https")),
      authority: Some(LocalBuf::from_static(b"localhost")),
      path: Some(LocalBuf::from_static(b"/echo")),
      field_li: vec![HeaderField::new(b"x-trace".to_vec(), b"demo".to_vec())],
      content_length: None,
    },
    b"hello",
  )
  .await?;
```

La configuration TLS de QUIC doit inclure `hio_h3::ALPN_H3` dans `alpn_protocols`.

## Interfaces

- `H3ServerConn` : `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn` : `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request` : `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody` : `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter` : `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader` : `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response` : `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg` : `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting` : paramètres contenus dans les trames `SETTINGS` de la contrepartie.
- `QpackEncoder` et `QpackDecoder` : `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` et `static_entry` : table dynamique et entrées statiques de la RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` et `validate_field` : types d'en-têtes décodés et validation syntaxique des champs.
- `response_from_field` et `trailer_from_field` : analyse des segments d'en-têtes de réponse et de segments trailer ; chaque champ ne fait l'objet que d'un seul balayage syntaxique, et `content-length` est analysé au cours de ce même balayage.
- `Error`, `Result`, `code` et `ALPN_H3` : types d'erreurs et constantes de protocole.
