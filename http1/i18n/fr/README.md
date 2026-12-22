[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Anglais](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Chinois simplifié](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Stratification en trames de la couche octets HTTP/1.1, commune au client et au serveur hio.

Les deux sens analysent le même format de ligne, de sorte que le noyau d'analyse sensible à la sécurité n'en conserve qu'une seule instance : division des lignes de champ, fenêtre de prélecture, décodage du transfert chunked et repliement des champs de connexion/trame. La table des tokens RFC 9110 et l'analyse des octets de contrôle proviennent de [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) et sont partagées avec HTTP/2 et HTTP/3. Chaque couche de protocole ne conserve que sa propre ligne de démarrage, sa politique de direction et sa correspondance d'erreurs.

## Caractéristiques principales

- L'analyse partagée des octets de contrôle traite huit octets par mot machine ; la table des tokens est générée à la compilation.
- Les noms et les valeurs de champ sont des intervalles d'octets dans la fenêtre de lecture ; la division des champs ne copie pas le contenu.
- La fenêtre de lecture n'avance qu'au-delà des positions déjà consommées, sans déplacer les octets ; l'en-tête complet est directement découpé en vues sans copie du même bloc.
- Le seul analyseur incrémental d'en-têtes conserve le curseur de ligne, les indicateurs de CRLF et de ligne vide, le compteur de champs ainsi que deux seuils maximaux ; le client et le serveur ne fournissent que la ligne de démarrage, la politique de direction et la construction des erreurs.
- Le repliement des champs `Connection`, `Content-Length` et `Transfer-Encoding` est implémenté une seule fois dans ce crate ; les deux extrémités ne choisissent que les stratégies pour les longueurs redondantes et les encodages inconnus.
- Le décodeur chunked ne conserve que la machine à états ; la fenêtre de lecture, le transfert et les délais d'attente sont fournis par la connexion.
- Un seul type d'erreur distingue le smuggling, les erreurs de protocole, de champ, les dépassements, l'EOF, les délais d'attente et les échecs de transfert ; chaque côté les mappe ensuite à ses propres erreurs.
- Dépend uniquement de `hio_buf`, `hio_exec` et `hio_trait`, sans se lier à un transport ou à une boucle d'événements spécifique.

## Utilisation

Découper les champs d'une ligne :

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name et field.val empruntent les octets d'entrée.
```

Lire l'en-tête sur n'importe quel transport `AsyncReadRent`, puis lire le corps chunked :

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Continuer à remplir la fenêtre de lecture jusqu'à ce qu'elle contienne l'en-tête complet, puis en extraire l'en-tête.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Transférer les octets à l'appelant, puis les consommer.
  body.consume(cnt);
}
```

## Interfaces

- Grammaire : `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Intervalles : `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Repliement de trame : `Framing`, `FramingErr`, `ContentLenPolicy`.
- Fenêtre de lecture : `Recv`.
- Analyse d'en-tête : `HeadScan`, `HeadLine`.
- Corps : `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Erreurs : `FrameErr`, `TXT_BARE_LF`, ainsi que les messages textuels `text` partagés entre le client et le serveur.
