# Listen To Me Now — vision et feuille de route

## Vision
Un lecteur de musique locale qui s'ouvre instantanément, qui respecte parfaitement tes fichiers, qui donne envie d'y revenir parce qu'il est beau et attentionné, et qui cache un vrai outil d'ingé son pour ceux qui le veulent.

---

## Fonctionnalités

### Le cœur (tout le monde)
- Bibliothèque : choix des dossiers à surveiller, tri par artistes / albums / titres / genres / dossiers, recherche instantanée (dès la première lettre).
- Lecteur : lecture, pause, suivant, précédent, aléatoire, répétition, barre de progression précise.
- File d'attente : « lire ensuite », « ajouter à la file », réorganiser par glisser-déposer.
- Playlists : créer, renommer, réordonner, import/export M3U.
- Enchaînement sans blanc (gapless) entre les pistes d'un même album.
- Fondu enchaîné simple (crossfade) entre les morceaux, réglable de 0 à 12 s.
- Égaliseur simple (5 bandes + préréglages).
- Normalisation du volume (ReplayGain : piste ou album).
- Paroles : fichiers `.lrc` synchronisés et paroles intégrées aux tags.
- Minuterie de sommeil (avec fondu de fin).
- Lecture en arrière-plan, contrôles sur l'écran verrouillé, casque Bluetooth, touches multimédia du clavier.

### Le plaisir (ce qui donne envie de rester)
- **Couleurs vivantes** : toute l'interface prend les teintes de la pochette en cours, avec une transition douce entre deux morceaux.
- **Écran « En cours de lecture »** soigné : grande pochette, léger flou animé en arrière-plan, visualiseur discret (désactivable).
- **Mon année en musique** (façon Wrapped), disponible en décembre et à la demande : titres, artistes et albums les plus écoutés, minutes d'écoute, « ton heure préférée », « ton mois le plus intense », artiste découvert cette année. Présenté en cartes animées qu'on fait défiler, chacune exportable en image pour la partager.
- **Récap du mois** plus léger, chaque 1er du mois.
- **Petits moments** : « 100e écoute de ce titre ! », « Il y a un an, tu écoutais… », « Tu n'as pas écouté cet album depuis 6 mois ». Rares et discrets, jamais en notification insistante.
- **Mix automatiques** sur l'appareil : « Tes incontournables », « Redécouvertes » (aimés mais oubliés), « Ambiance du soir » (selon l'heure habituelle d'écoute).
- **Statistiques** consultables à tout moment.
- **Thèmes** : sombre, clair, AMOLED noir pur, et accent personnalisé.

### Prise en main
- Premier lancement : 3 écrans maximum (bienvenue → choisir ses dossiers → c'est parti). Le scan démarre tout de suite et la musique est jouable avant la fin du scan.
- Bulles d'aide contextuelles la première fois qu'on découvre un écran, jamais toutes d'un coup. Désactivables.
- Le mode Ingé Son a son propre mini-tutoriel quand on l'active.

### Mode Ingé Son (désactivé par défaut, activable dans Réglages)
- **Éditeur de transitions** entre deux pistes : formes d'onde superposées, point de départ et de fin du fondu, courbes (linéaire, puissance constante, logarithmique, en S), filtres passe-haut/passe-bas pendant la transition, préécoute.
- **Analyse** : tempo (BPM), tonalité (avec notation Camelot pour l'enchaînement harmonique), volume perçu (LUFS intégré, true peak, dynamique).
- **Synchronisation du tempo** entre deux pistes (avec ou sans conservation de la tonalité).
- **Points de repère** (cue points) et boucles sur chaque piste.
- **Égaliseur paramétrique** (jusqu'à 10 bandes, Q réglable) avec courbe visuelle.
- **Visualisation** : spectre en temps réel, spectrogramme, vu-mètres, corrélation de phase.
- **Infos techniques** de la piste et du chemin audio : format, fréquence, profondeur de bits, sortie bit-perfect oui/non, rééchantillonnage en cours.
- **Export d'un mix** (enchaînement de pistes avec leurs transitions) en WAV/FLAC.

---

## Plus tard (hors périmètre pour l'instant)
- Spotify : leur API ne permet pas à une appli tierce de lire librement tout le catalogue (lecture complète réservée à leurs SDK officiels, compte Premium obligatoire, accès développeur fortement restreint depuis 2024–2026). À réétudier le moment venu. Alternatives plus réalistes : serveurs perso (Navidrome/Subsonic, Jellyfin), radios web.
- Synchronisation entre appareils, Android Auto / CarPlay, Chromecast/DLNA.

---

## Phases

### Phase 0 — Mise en place
- Installer les outils sur Ubuntu : Flutter, Rust (rustup), dépendances de compilation Linux (clang, cmake, ninja, pkg-config, GTK3, ALSA), Android SDK.
- Créer le projet Flutter (`app/`) et la crate Rust (`native/`), les relier avec `flutter_rust_bridge`.
- Initialiser git, licence, README (FR + EN), CI GitHub Actions qui compile Linux + Android.
- **Terminé quand** : une fenêtre vide s'ouvre sur Ubuntu et sur un téléphone Android, et le Dart appelle une fonction Rust.

### Phase 1 — Le son
- Moteur Rust : décodage, sortie audio, lecture/pause/position, gapless, file d'attente côté moteur.
- Écran de test minimal pour lire un fichier.
- **Terminé quand** : un FLAC 24 bits/96 kHz se lit sans craquement, sans rééchantillonnage si la carte son le supporte, et le passage entre deux pistes d'un album est sans blanc.

### Phase 2 — La bibliothèque
- Choix des dossiers, scan incrémental en arrière-plan, lecture des tags et pochettes, base SQLite.
- Écrans bibliothèque + recherche instantanée.
- **Terminé quand** : 10 000 titres scannés sans bloquer l'interface, et l'appli redémarre en affichant la bibliothèque instantanément depuis le cache.

### Phase 3 — L'expérience
- Design complet : thème, couleurs dynamiques, écran « En cours », mini-lecteur, animations.
- Playlists, file d'attente, crossfade, égaliseur simple, ReplayGain, paroles, minuterie.
- Lecture en arrière-plan et contrôles système sur chaque plateforme.
- Onboarding + bulles d'aide. Traductions FR/EN complètes.

### Phase 4 — Le plaisir
- Enregistrement des écoutes (local), statistiques, petits moments, mix automatiques.
- « Mon année en musique » avec cartes animées et export en image.

### Phase 5 — Mode Ingé Son
- Analyse (BPM, tonalité, LUFS) en arrière-plan, EQ paramétrique, visualisations, éditeur de transitions, cue points, export de mix.

### Phase 6 — Toutes les plateformes et publication
- Builds Windows, iOS (via GitHub Actions macOS), paquets Linux (AppImage, .deb, Flatpak).
- Tests sur un vieil Android, mesure finale du temps de démarrage.
- Première version publique sur GitHub Releases.

---

## Mesures de démarrage
| Phase | Appareil | Temps jusqu'au premier écran utilisable |
|---|---|---|
| 0 (fenêtre vide + appel Rust) | PC Ubuntu 24.04, 13th Gen Intel(R) Core(TM) i7-1355U, build profile | 106–137 ms (premier frame rasterisé, 3 mesures, `flutter run --profile --trace-startup`) |
| 0 (fenêtre vide + appel Rust) | Redmi Note 11 Pro 5G (2022, Android 13), build profile | 378–412 ms (2 mesures à chaud) ; 1,14 s au tout premier lancement après installation. Pas encore mesuré sur un Android 2016–2017. |
| 1, étape 8 (écran lecteur, Riverpod, moteur non démarré) | PC Ubuntu 24.04, 13th Gen Intel(R) Core(TM) i7-1355U, build profile | 130–139 ms (premier frame rasterisé, 3 mesures, `flutter run --profile --trace-startup`) : inchangé |
| 1, étape 9 (écran lecteur, amorçage audio Android) | Redmi Note 11 Pro 5G (2022, Android 13), build profile | 587–652 ms jusqu'au premier frame (3 mesures à chaud) ; 962 ms au premier lancement après installation. Démarrage complet à froid vu par Android (`am start -W`, TotalTime) : 948–1 025 ms. L'amorçage audio (chargement du moteur + fréquence du mélangeur) coûte 9–12 ms. |
