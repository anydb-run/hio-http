[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Anglais](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Chinois simplifié](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Middleware HTTP générique de [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv) : IP client de confiance, CORS, limitation de taille du corps de requête et journalisation du temps d'exécution des requêtes.

Le middleware ne lit que les en-têtes de requête, l'extrémité distante de la connexion et les attributs de la requête. Il ne reconnaît ni les trames RPC, ni les cookies d'appareil, ni les codes de vérification ; les applications serveur ordinaires et le noyau RPC peuvent donc partager le même ensemble de couches.

## Fonctionnalités

- `RealIp` analyse successivement l'adresse client à partir de `CF-Connecting-IP`, `X-Real-IP` et de la dernière valeur de `X-Forwarded-For` ; il prend en charge les formats `ip:port` et `[ipv6]:port`. Les en-têtes de proxy ne sont lus que si la confiance est explicitement activée. Un en-tête à valeur unique doit apparaître exactement une fois et être analysé dans son intégralité ; s'il est dupliqué ou contient des virgules, il est rejeté. Le premier en-tête existant dans l'ordre ci-dessus prend en charge la résolution exclusivement ; s'il n'y a aucun en-tête candidat ou s'il ne peut être analysé, on revient à l'adresse de l'extrémité distante de la connexion. Pour analyser un en-tête séparément, appelez `RealIp::parse_head`.
- `set_real_ip` écrit l'`IpAddr` déjà analysée dans les attributs de la requête ; `real_ip_of` / `real_ip_of_attr` la lisent et reviennent à l'extrémité distante en cas d'échec. `Ip` encapsule l'adresse en tant que valeur de requête.
- `Cors` répond avec un `204` aux requêtes de pré-vol `OPTIONS` portant `Access-Control-Request-Method` et annonce les méthodes et en-têtes autorisés ; les requêtes `OPTIONS` ordinaires sont routées normalement. `Cors::new` autorise par défaut toutes les origines sans jetons d'identité ; la réponse inclut donc `*` et ne contient aucun champ d'identité. Les jetons d'identité sont activés explicitement via `with_credential(true)` ; la stratégie générique renvoie ensuite l'origine de la requête au lieu de `*`. Une stratégie dépendant de l'origine envoie toujours `Vary: Origin`, même si la requête ne contient pas d'origine. Les origines dupliquées sont rejetées : elles ne participent ni au pré-vol, ni à la réponse. `CorsOrigin` prend en charge les origines quelconques, la réémission de l'origine et des listes fixes. Par défaut, seul l'en-tête `content-type` est autorisé ; les autres doivent être ajoutés explicitement via `allow_header`.
- `BodyLimit` rejette la requête avec le code `413` si la longueur déclarée ou le corps de requête reçu dépasse la limite.
- `TraceLog` enregistre via `log` sur la cible `hio_srv_mw::trace` la méthode, le chemin, le code d'état final, l'adresse client résolue et le temps d'exécution, et joint sous forme de paires clé-valeur structurées le nombre d'octets de la réponse `byte` ainsi que le résultat non nominal du flux `outcome`. Pour les réponses tamponnées non en flux, `byte` prend la valeur de `Response::body_len` au retour du middleware, soit avant la compression intégrée au serveur et l'encodage effectué par `CompressLayer::new` / `with_cfg` lors de la phase d'écriture ; si vous utilisez une pile personnalisée `CompressLayer::with_stack` et souhaitez inclure la longueur encodée de la réponse tamponnée, placez `CompressLayer::with_stack` à l'intérieur de `TraceLog`. Pour les réponses en flux classiques et celles dont les en-têtes sont écrits en différé, le journal est émis après la fin ou l'interruption du flux ; le temps d'exécution, le code d'état et `byte` sont enregistrés selon les octets réellement écrits sur le réseau après compression. Le niveau de journalisation est automatiquement déterminé en fonction du code d'état et du résultat du flux : `Info`, `Warn` (4xx ou `aborted`) ou `Error` (5xx ou `io_err`) ; si la cible n'a pas activé `Error`, le temps d'exécution n'est pas mesuré.

## Utilisation

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Les origines avec jetons d'identité et les en-têtes de code de vérification doivent être explicitement autorisés
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Les couches enregistrées ultérieurement se trouvent à l'extérieur ; RealIp doit d'abord résoudre l'adresse pour que TraceLog puisse enregistrer la vraie IP du client.
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Ces couches peuvent également être attachées directement au routeur de `hio_srv`.

`Ip` est intégré au noyau RPC via un extracteur :

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Interfaces

- `RealIp` : `new`, `trusted`, `with_trusted`, `parse_head` ; implémente `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr` : fonctions d'écriture et de lecture typées ; la clé d'attribut est une constante interne et ne peut stocker qu'un `IpAddr`.
- `Ip` : `get`, ainsi que le champ d'adresse public ; implémente `hix::Extract`, les fonctions métier le reçoivent via `Ext<Ip>`.
- `Cors` et `CorsOrigin` : `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit` : `new`.
- `TraceLog` : `new`.
