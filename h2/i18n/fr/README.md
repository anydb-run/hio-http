[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Anglais](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Chinois simplifié](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitives de format de ligne HTTP/2 partagées entre le client et le serveur hio.

Elles regroupent les éléments que les deux parties doivent maintenir identiques : le HPACK de la RFC 7541, le codage/décodage des trames de la RFC 9113, ainsi que la porte de diffusion générationnelle sur un seul cœur. Les tampons utilisent uniformément `hio_buf::LocalBuf` ; les champs décodés et les charges utiles des trames pointent vers la fenêtre de lecture de la transmission, sans copie supplémentaire. Les modules sont indépendants les uns des autres, et l'appelant n'introduit que les parties dont il a besoin.

## Caractéristiques principales

- La table statique HPACK est générée au moment de la compilation ; le codage des champs fréquemment utilisés ne nécessite qu'une seule recherche en table, sans balayage ni allocation.
- La table Huffman provient de `hio_http_base` ; le décodeur utilise une table rapide de 12 bits pour extraire un à deux symboles d'un coup, puis bascule sur le décodage bit à bit conforme à la spécification pour les codes longs ; les bits de remplissage, le EOS intégré et la limite de décompression sont tous vérifiés.
- La table dynamique concentre les octets des entrées dans un seul `LocalBufMut` et ne maintient un index circulaire que pour les descripteurs ; la chaîne de hachage des noms permet, que ce soit pour une correspondance exacte ou une correspondance sur le nom seul, de n'effectuer qu'un seul parcours.
- Même si le décodeur dépasse la limite fixée par l'appelant, il consomme l'intégralité du bloc d'en-tête, garantissant ainsi la synchronisation de la table dynamique partagée avec le pair ; le dépassement ne fait échouer que le flux concerné.
- Le lecteur de trames réutilise la même fenêtre de lecture ; les trames complètes sont directement découpées en vues de la fenêtre, les petites trames n'augmentent pas le nombre de lectures et ne font pas l'objet d'une allocation distincte.
- La porte de diffusion générationnelle utilise un `Cell<u64>` pour enregistrer l'âge ; les attendants remplacent d'abord l'âge avant de s'enregistrer, de sorte qu'aucun changement d'état survenant entre la vérification et l'enregistrement ne fait perdre le réveil.
- Chaque attente détient un nœud indépendant ; plusieurs attentes partageant le même réveilleur de tâche ne se réveillent ni ne s'annulent mutuellement.
- Ne dépend que de `hio_buf`, `hio_sync` et `hio_trait`, sans être lié à une transmission ou à une boucle d'événements spécifique.

## Utilisation

Les trois modules peuvent être importés séparément. Lire une trame :

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx est n'importe quelle transmission AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id et frame.payload
}
```

Décoder un bloc d'en-tête de requête :

```rust
use hio_h2::hpack::HpackDecoder;

// raw est le bloc d'en-tête complet sous forme de LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size correspond à la valeur header list size de la section 6.5.2 de la RFC 9113.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name et field.val sont des vues LocalBuf.
  }
}
```

Coder un champ :

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Attendre un changement d'état partagé :

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Interfaces

- `frame` : `Frame` et `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, ainsi que les constantes relatives aux types de trames, aux indicateurs, aux codes d'erreur, aux identifiants de paramètres et aux tailles.
- `head` : `PendingHead`, `HeadFragErr` et `MAX_EMPTY_FRAG`, assemblage incrémental des blocs d'en-tête sur `CONTINUATION` selon la limite en octets et le budget de trames vides.
- `hpack` : `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` et `ENTRY_OVERHEAD` ; vérification de la section de traînée via `trailer_ok` ; le codage/décodage Huffman est réexporté par `hio_http_base` : `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate` : `Gate::new`, `ver`, `bump` et `wait`.
- `mux` : machine à états de multiplexage de connexion commune au client et au serveur (`conn::{Conn, Slot, Role, Fail}`), fenêtre de réception et comptage de crédit (`flow::{ConnFlow, StreamFlow}`), espace d'identification des flux (`id::StreamId`), file d'attente des trames sortantes (`out::{Out, MAX_PENDING_CTRL}`), tâches d'écriture par lots (`pump::{Writer, write_pump}`, avec rétrogradation séquentielle automatique en cas de `Unsupported`) et envoi du corps sous contrôle de flux (`send::{Env, SendSlot, SendEnd, send_body}`).
