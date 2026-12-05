# Listen To Me Now

*[Read in English](README.md)*

> Nom provisoire. Développement en cours : rien n'est encore utilisable.

Un lecteur de musique **locale** qui s'ouvre instantanément, respecte tes fichiers au bit près et donne envie d'y revenir, avec une boîte à outils cachée pour les ingés son.

## Principes

1. **Ouverture instantanée** : premier écran utilisable en moins de 1 s sur PC, moins de 2 s sur un Android d'entrée de gamme de 2016–2017.
2. **Lecture fidèle** : bit-perfect quand c'est possible, traitement interne en 64 bits flottants, pas de rééchantillonnage inutile, pas de faux « enrichissement ».
3. **Simple par défaut, puissant sur demande** : les outils techniques vivent dans un *mode Ingé Son* à activer.
4. **Le plaisir sans manipulation** : couleurs tirées de la pochette, récap annuel, petites surprises. Pas de notifications culpabilisantes, de séries ou de faux compteurs.
5. **Tout reste sur ton appareil** : pas de télémétrie, pas de compte, statistiques locales.

## Plateformes

Windows 10+, Linux (x64, arm64), Android 8+, iOS 15+.

## Technologies

- **Interface** : [Flutter](https://flutter.dev) (Dart), moteur de rendu Impeller.
- **Moteur audio** : Rust (`symphonia`, `cpal`, `rubato`, `lofty`, `rusqlite`), relié via [`flutter_rust_bridge`](https://github.com/fzyzcjy/flutter_rust_bridge).

## Organisation du dépôt

```
app/      Application Flutter (interface)
native/   Crate Rust : moteur audio, scan de la bibliothèque, base de données, analyse
docs/     Feuille de route et décisions d'architecture
```

## Compiler (Linux)

Prérequis : Flutter (stable), Rust (stable) et les outils de compilation Linux :

```sh
sudo apt install clang cmake ninja-build pkg-config libgtk-3-dev libasound2-dev libstdc++-12-dev
cargo install flutter_rust_bridge_codegen
```

Puis :

```sh
cd app
flutter run -d linux                       # lancer l'appli
flutter test integration_test -d linux     # tests d'intégration
cd ../native && cargo test                 # tests du moteur
```

Après une modification de l'API Rust dans `native/src/api/`, régénère le pont depuis `app/` avec `flutter_rust_bridge_codegen generate`.

## Feuille de route

Voir [docs/ROADMAP.md](docs/ROADMAP.md).

## Licence

[GPL-3.0](LICENSE). Tu peux utiliser, modifier et redistribuer ce logiciel ; les versions modifiées que tu distribues doivent rester open source sous la même licence.
