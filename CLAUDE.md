# Listen To Me Now — instructions pour Claude Code

> Nom provisoire. Lecteur de musique **local**, open source (GitHub), multiplateforme.
> Le plan détaillé et la feuille de route sont dans `docs/ROADMAP.md` : lis-le au début de chaque nouvelle phase.

## L'utilisateur
- Le propriétaire du projet débute avec Claude Code : explique brièvement ce que tu fais, en français, et tutoie-le.
- Avant d'installer un outil système (apt, snap, rustup, Android SDK), dis ce que tu vas installer et pourquoi.
- Travaille par petites étapes vérifiables. Après chaque étape : ça compile, les tests passent, l'appli se lance.

## Les 5 règles du produit (par ordre de priorité)
1. **Ouverture ultra rapide.** Premier écran utilisable en moins de 1 s sur PC, et en moins de 2 s sur un Android d'entrée de gamme de 2016–2017. Rien de lourd au démarrage : le scan de la bibliothèque, les pochettes et les statistiques se chargent après le premier affichage, en arrière-plan.
2. **Lecture fidèle (bit-perfect quand c'est possible).** On ne dégrade jamais le fichier : pas de rééchantillonnage inutile, traitement interne en 64 bits flottants, rééchantillonnage de haute qualité seulement si la sortie l'impose, volume logiciel avec dithering. Jamais de « faux » enrichissement du son par défaut.
3. **Simple par défaut, puissant sur demande.** L'interface normale reste épurée. Tout ce qui est technique vit dans le **mode Ingé Son**, désactivé par défaut.
4. **Le plaisir sans manipulation.** Animations soignées, couleurs tirées de la pochette, récap annuel, petites surprises : oui. Notifications culpabilisantes, séries à ne pas perdre, faux compteurs : non.
5. **Tout reste sur l'appareil.** Pas de télémétrie, pas de compte, statistiques stockées localement.

## Plateformes cibles
Windows 10+, Linux (Ubuntu/Debian/Kali, x64 et arm64), Android 8+ (API 26, imposé par AAudio — voir docs/adr/0001), iOS 15+.
L'iOS se compile sur macOS uniquement : on utilisera GitHub Actions (runners macOS) pour ça, ne tente pas de le compiler en local sur Ubuntu.
La taille de l'appli n'est pas une contrainte (jusqu'à environ 4 Go), mais le temps de démarrage en est une.

## Stack technique
- **Interface** : Flutter (Dart), moteur de rendu Impeller, gestion d'état Riverpod, navigation go_router.
- **Moteur audio** : Rust, branché à Flutter via `flutter_rust_bridge`.
  - Décodage : `symphonia` (FLAC, MP3, AAC/M4A, ALAC, WAV/AIFF, Vorbis). Opus via `libopus` si besoin.
  - Sortie : `cpal` (WASAPI, ALSA/PipeWire, CoreAudio, AAudio). Bit-perfect : sortie partagée par défaut ; « Sortie directe (exclusive) » proposée dans le mode Ingé Son (accès direct ALSA `hw:`, mode exclusif WASAPI).
  - Rééchantillonnage : `rubato`. Tags : `lofty`.
  - Le thread audio est temps réel : aucune allocation, aucun verrou bloquant, aucune E/S dedans.
- **Bibliothèque et statistiques** : SQLite (via le Rust, `rusqlite`), index des fichiers mis à jour de façon incrémentale.
- **Lecture en arrière-plan / écran verrouillé** : `audio_service` côté Flutter, branché au moteur Rust.

## Organisation du dépôt
```
app/            # application Flutter (UI)
  lib/
    core/       # thème, couleurs, i18n, routing
    features/   # un dossier par fonctionnalité (player, library, queue, stats, wrapped, engineer…)
  l10n/         # traductions ARB (fr, en)
native/         # crate Rust : moteur audio, scan, base de données, analyse (BPM, LUFS…)
docs/           # ROADMAP.md, décisions d'architecture (docs/adr/)
.github/        # CI : build Linux/Windows/Android/iOS, tests
```

## Conventions
- Code, noms de variables et commentaires **en anglais** (projet open source). Textes de l'interface via fichiers ARB, **français + anglais** dès le départ : aucun texte écrit en dur.
- Licence : GPL-3.0 (à confirmer avec le propriétaire avant le premier commit public).
- Commits en anglais, style Conventional Commits (`feat:`, `fix:`…).
- Tests : `flutter test` pour l'UI/logique, `cargo test` pour le moteur. Le moteur audio a des tests sur des fichiers de référence (comparaison des échantillons décodés).
- Mesure le temps de démarrage à chaque phase (`flutter run --profile` + trace) et note le chiffre dans `docs/ROADMAP.md`.

## Design (résumé — détails dans docs/ROADMAP.md)
- Thème sombre par défaut (fond « nuit » `#0E0F1A`), thème clair disponible.
- Couleur d'accent **dynamique** extraite de la pochette en cours (contraste vérifié, WCAG AA minimum).
- Accent de marque quand il n'y a pas de pochette : dégradé violet `#7C5CFF` → corail `#FF5C8A`.
- Animations de 150–300 ms, désactivables (respect du réglage « réduire les animations » du système).
