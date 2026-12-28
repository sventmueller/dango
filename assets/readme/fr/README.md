<p><img src="../../readme-icon.png" alt="Icône de Dango" width="147" height="147"></p>

# Dango

**L’éditeur macOS natif pour travailler avec des agents de code.**

Dango réunit le code, les agents qui le modifient et tout ce qui les entoure dans une seule fenêtre, où chaque projet est un espace de travail de sa barre latérale, sur ce Mac ou sur un serveur via SSH : un éditeur avec serveurs de langage et prédictions pendant la saisie, des terminaux, un navigateur, Git, la CI, un débogueur et des fils IA avec Claude, Codex, Antigravity, OpenCode ou un agent intégré à l’app. La Software Factory transforme un objectif en un ordre de travail que des agents planifient, construisent et vérifient, pendant que vous approuvez le plan et acceptez le résultat, et l’app iPhone garde un œil sur vos agents quand vous êtes loin du Mac. Chaque agent travaille dans la même chronologie, demande avant de modifier des fichiers ou d’exécuter des commandes, et laisse un point de contrôle avant chaque prompt, pour que vous puissiez examiner et annuler ce qu’il a fait, message par message. Rien de ce qu’un dossier configure ne s’exécute avant que vous lui fassiez confiance, et le texte venu de l’extérieur parvient à un agent marqué comme non fiable. Dictez dans l’éditeur et dans le champ de message ; la reconnaissance vocale peut rester sur votre Mac. Dango est écrit en Rust sur de vrais contrôles AppKit, sans Electron, parle 35 langues et n’a aucune télémétrie.

[![Télécharger Dango (Apple Silicon)](https://img.shields.io/badge/T%C3%A9l%C3%A9charger_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Télécharger Dango (Intel)](https://img.shields.io/badge/T%C3%A9l%C3%A9charger_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): signés et notarisés par Apple, pour macOS 14 ou ultérieur sur Apple Silicon et Intel.

**Vous avez trouvé un bug ?** [Ouvrez une issue](https://github.com/sventmueller/dango/issues/new) et indiquez avec quel agent et dans quel type de projet il s’est produit.

[![Rust, édition 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 ou ultérieur](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon et Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit via objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminal : Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 langues d’interface](https://img.shields.io/badge/languages-35-4C9A2A) ![Aucune télémétrie](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Signé avec le Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Licence : MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#licence)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · **Français** · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Sommaire

- [Fonctionnalités en bref](#fonctionnalités-en-bref)
- [Configuration requise](#configuration-requise)
- [Installation](#installation)
- [Premiers pas](#premiers-pas)
- [Espaces de travail](#espaces-de-travail)
  - [Espaces de travail distants](#espaces-de-travail-distants)
- [Agents IA](#agents-ia)
  - [La chronologie](#la-chronologie)
  - [Autorisations et modes](#autorisations-et-modes)
  - [Points de contrôle et worktrees](#points-de-contrôle-et-worktrees)
  - [Outils pour les agents](#outils-pour-les-agents)
  - [Transmettre un fil](#transmettre-un-fil)
  - [Comptes](#comptes)
- [Software Factory](#software-factory)
- [Automatisation](#automatisation)
- [App iPhone](#app-iphone)
  - [Installer l’app sur votre iPhone](#installer-lapp-sur-votre-iphone)
- [Éditeur](#éditeur)
- [Serveurs de langage](#serveurs-de-langage)
- [Tests](#tests)
- [Débogueur](#débogueur)
- [Terminal](#terminal)
- [Navigateur](#navigateur)
- [Git](#git)
- [CI](#ci)
- [Conteneurs](#conteneurs)
- [Markdown](#markdown)
- [Dictée](#dictée)
- [Confiance](#confiance)
- [Sandbox](#sandbox)
- [Apparence et accessibilité](#apparence-et-accessibilité)
- [Langues](#langues)
- [Raccourcis clavier](#raccourcis-clavier)
- [Confidentialité et sécurité](#confidentialité-et-sécurité)
- [Emplacement des données](#emplacement-des-données)
- [Limites connues](#limites-connues)
- [Compiler depuis les sources](#compiler-depuis-les-sources)
- [Licence](#licence)

## Fonctionnalités en bref

- **Tous les agents dans une seule chronologie.** Claude via sa propre commande `claude`, Codex, Antigravity et OpenCode via l’Agent Client Protocol, d’autres depuis le registre ACP, et un agent intégré à l’app pour Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama et LM Studio. Réponses, appels d’outils, demandes d’autorisation, plans, tâches, sous-agents et tâches d’arrière-plan ont le même aspect, quel que soit l’agent.
- **Examiner et annuler.** Avant chaque prompt, Dango conserve un point de contrôle. Ce qu’un agent a modifié peut être examiné et annulé message par message, et un fil peut travailler dans son propre worktree Git et livrer son travail par fusion ou cherry-pick.
- **Des agents qui se servent de Dango.** Chaque agent reçoit les outils de Dango sans configuration : il lance d’autres agents et les suit, interroge les serveurs de langage, regarde votre page dans son propre onglet de navigateur et lit les terminaux et les journaux de CI. Tout ce qui a un effet vous est d’abord demandé. Un fil arrivé à sa limite continue avec un autre agent.
- **Espaces de travail, locaux et distants.** Chaque projet est un espace de travail dans la barre latérale de la fenêtre ; un clic suffit pour passer de l’un à l’autre, et les autres continuent de tourner. Un espace de travail peut aussi se trouver sur un serveur : Dango s’y connecte avec votre propre `ssh`, y exécute terminaux, Git et agents, et garde une copie en lecture seule sur le Mac. Fichiers, terminaux, pages web, fils IA, diffs et aperçus sont des onglets macOS, et un onglet se divise en zones. La barre latérale contient Espaces de travail, Fichiers, Recherche, Agents, Software Factory, Automatisation, Git, Tests, Déboguer, Conteneurs et CI.
- **La Software Factory.** Un ordre de travail est un objectif assorti de critères vérifiables. Des agents aux rôles fixes le planifient, le construisent et le relisent dans leur propre worktree ; vous approuvez le plan et acceptez le résultat, et rien n’est fusionné sans vous.
- **L’automatisation.** Le prompt d’un agent, un script ou un ordre de travail aux moments que vous fixez, sur ce Mac ou sur un serveur, même quand Dango est fermé. Les issues de GitHub et de GitLab ne sont traitées qu’après le feu vert d’un mainteneur.
- **L’app iPhone.** Vos espaces de travail, fils d’agents, ordres de travail, Git, CI, terminaux et fichiers sur le téléphone, via votre propre iCloud : répondez à la question d’un agent, envoyez un prompt, regardez ce qu’il a modifié ou parlez à l’app en voiture. Elle n’est pas encore sur l’App Store ; voir [Installer l’app sur votre iPhone](#installer-lapp-sur-votre-iphone).
- **Un vrai éditeur de code.** Couleurs syntaxiques, plusieurs points d’insertion, repli, `.editorconfig`, serveurs de langage pour 21 langages avec complétion, atteindre la définition, références, renommage, corrections rapides et hiérarchies, et prédictions pendant la saisie par GitHub Copilot ou un modèle local.
- **Débogueur, Git et CI intégrés.** Points d’arrêt et pas à pas pour Rust, C, C++, Swift, Go, JavaScript, TypeScript et Python ; indexation de blocs isolés, branches, stashes, conflits et graphe des commits ; exécutions, jobs et journaux de GitHub Actions et GitLab CI.
- **Le terminal de Tapa.** Des blocs de commandes dont vous copiez, enregistrez ou transmettez la sortie à un agent, un champ de saisie avec des suggestions tirées de votre historique et du projet, une recherche dans tout l’historique, les images de Kitty, Sixel et iTerm2, et les notifications et la progression des programmes qui y tournent.
- **Prudent avec vos dossiers.** Un dossier auquel vous ne faites pas confiance ne lance rien : ni processus Git, ni serveurs de langage, ni hooks, ni agents. Les commandes Git destructrices ne sont jamais autorisées définitivement, et les commits sont vérifiés à la recherche de secrets.
- **Dictée.** Parlez dans l’éditeur et dans le champ de message, en ligne via OpenAI ou Groq, ou localement avec Whisper et Parakeet.
- **Natif jusqu’au bout.** Fenêtres, onglets, menus et barres d’outils AppKit, TextKit 2 pour l’éditeur, Metal pour le terminal, WebKit uniquement dans l’onglet du navigateur. Le mode sombre, Augmenter le contraste et VoiceOver fonctionnent comme dans toute app Mac.
- **Dans votre langue.** L’interface existe en 35 langues : allemand, anglais, arabe, catalan, chinois (simplifié), chinois (traditionnel), coréen, croate, danois, espagnol, finnois, français, grec, hébreu, hindi, hongrois, indonésien, italien, japonais, malais, néerlandais, norvégien, polonais, portugais (Brésil), portugais (Portugal), roumain, russe, slovaque, slovène, suédois, tchèque, thaï, turc, ukrainien et vietnamien.

## Configuration requise

- macOS 14 Sonoma ou ultérieur, sur Apple Silicon ou Intel. Dango est développé et testé sur macOS 27.
- Pour les fils IA, l’agent que vous voulez utiliser ; voir [Agents IA](#agents-ia).
- Pour les serveurs de langage et les adaptateurs de débogage, que Dango installe à votre demande : Go pour gopls et `dlv` ; Node.js pour les serveurs TypeScript, Python, PHP, JSON, YAML, CSS, HTML et shell et pour le débogueur JavaScript ; les Xcode Command Line Tools pour clangd, sourcekit-lsp et `lldb-dap`. rust-analyzer est téléchargé depuis ses versions GitHub.
- Pour les prédictions pendant la saisie, un abonnement GitHub Copilot (le gratuit suffit), ou un modèle fill-in-the-middle dans Ollama ou LM Studio.
- Pour les espaces de travail distants, un accès `ssh` à un serveur Linux ou macOS disposant de `sha256sum` ou `shasum`, `find` et `mv` ; rien ne doit y être installé.
- Pour l’app iPhone, un iPhone sous iOS 18 ou ultérieur, connecté au même compte Apple que le Mac, et pour la commande vocale votre propre clé OpenAI.

## Installation

**Depuis l’image disque.** Chaque version a deux images disque, `Dango-<version>-arm64.dmg` pour Apple Silicon et `Dango-<version>-x86_64.dmg` pour Intel, toutes deux signées avec un Developer ID et notarisées par Apple. Ouvrez celle de votre Mac et faites glisser Dango sur le dossier Applications. Homebrew choisit la bonne avec `brew install --cask sventmueller/tap/dango`.

**Mises à jour.** Dango installé depuis l’image disque se tient à jour avec [Sparkle](https://sparkle-project.org). Au deuxième lancement, il demande s’il peut rechercher les mises à jour de lui-même ; tant que vous n’avez pas accepté, il n’envoie aucune requête. **Dango › Rechercher les mises à jour…** vérifie immédiatement. Les mises à jour sont signées avec la clé propre de l’app, que Sparkle vérifie avant d’installer quoi que ce soit. Une version compilée par vos soins n’a pas de mise à jour automatique.

**Depuis les sources.** Voir [Compiler depuis les sources](#compiler-depuis-les-sources), puis déplacez `target/release/Dango.app` dans `/Applications`.

**La commande de terminal.** **Dango › Installer la commande « dango »…** écrit un petit script dans `~/.local/bin/dango`, sans droits d’administrateur ; `~/.local/bin` doit figurer dans votre `PATH`. Ensuite, `dango .` ouvre le dossier actuel et `dango file.rs` un fichier. Dango ne remplace jamais à cet endroit un fichier qu’il n’a pas écrit lui-même.

## Premiers pas

1. **Ouvrez un dossier** avec ⌘O ou `dango <folder>`. La première fois, Dango vous demande si vous lui faites confiance (voir [Confiance](#confiance)).
2. **La barre latérale** passe d’Espaces de travail à Fichiers (⌘1), Recherche (⌘2), Agents (⌘3), Software Factory (⌘9), Git (⌘4), Tests (⌘5), Déboguer (⌘6), Conteneurs (⌘8) et CI (⌘7) ; un clic droit masque ceux que vous n’utilisez pas, et ⌃⌘S replie la barre latérale.
3. **Chaque document est un onglet** de la fenêtre, les onglets propres à macOS. Le « + » au bout de la barre d’onglets et ⌘T proposent un nouveau fichier, un terminal, le navigateur et chaque agent installé, aussi dans son propre worktree Git ; maintenir le « + » enfoncé affiche la même chose sous forme de menu. **Présentation › Zones** divise un onglet vers la droite (⌃⌘T) ou vers le bas (⌃⌥⌘T).
4. **Ouverture rapide** avec ⌘P trouve les fichiers, et avec `#` les symboles du projet ; ⇧⌘F recherche et remplace dans le projet.
5. **Parlez à un agent** dans un onglet IA. ⌘Esc place le focus clavier dans son champ de message et l’en ressort.
6. **Réglages** avec ⌘, contient les pages Général, Terminal, CI, Agents, Software Factory, Agent intégré, Serveur de langage, Dictée et Prédiction.

La barre d’outils contient retour et avance parmi les endroits que vous avez modifiés (⌃- et ⌃⇧-), la branche, des boutons pour un nouveau terminal, un nouveau fil IA et un nouvel onglet de navigateur, Diviser à droite et Diviser vers le bas, le champ de saisie du terminal, Ouverture rapide et l’aperçu des activités, qui liste tout ce qui tourne. Le premier onglet d’un espace de travail est sa page d’accueil, avec la branche du projet, ses modifications, l’état de sa CI et les sessions récentes à reprendre. **Ouvrir à côté** dans le menu contextuel d’un fichier affiche un second document à côté du premier. Après un redémarrage ou un plantage, chaque fenêtre revient avec ses onglets, et les éditeurs avec du texte non enregistré reviennent avec ce texte. Images, audio, vidéo, polices et documents Office s’ouvrent dans un onglet via Coup d’œil, les PDF via PDFKit.

## Espaces de travail

Le panneau Espaces de travail, en haut de la barre latérale, liste les projets d’une fenêtre. Un clic passe à l’un d’eux tandis que les autres continuent de tourner, et un point signale un espace de travail dont les agents travaillent ou vous attendent. Faites glisser les lignes pour les réordonner ; le menu contextuel renomme un espace de travail, l’affiche dans le Finder, copie son chemin ou le retire, et « + » propose les dossiers récents et **Ordinateur distant…**. Un dossier que vous ouvrez rejoint la fenêtre au premier plan, **Fenêtre › Nouvel espace de travail…** en ajoute un, et ⌃⌘] et ⌃⌘[ passent au suivant et au précédent. Au lancement, les fenêtres reviennent avec leurs espaces de travail. **Réglages › Général › Espaces de travail dans la barre latérale** désactive ce fonctionnement, et chaque dossier retrouve sa propre fenêtre.

### Espaces de travail distants

**Ordinateur distant…** dans le panneau Espaces de travail, ou **Fichier › Ouvrir un dossier sur un ordinateur distant…**, ouvre un dossier sur un serveur via SSH. Dango utilise le `ssh` du système avec votre configuration et vos clés, et n’installe rien sur le serveur. La ligne affiche le compte, le dossier et l’état de la connexion ; son menu contextuel reconnecte, détache ou modifie la connexion, et l’espace de travail se reconnecte après un redémarrage.

- **Sur le serveur :** terminaux, agents, enregistrement, création, renommage et suppression de fichiers, et Git avec état, indexation, commits, stashes et push. Le débogueur y tourne pour Go, Node.js, Python et Rust (Rust nécessite LLDB sur le serveur).
- **Sur le Mac :** une copie en lecture seule du dossier, que lisent la liste des fichiers, la recherche, Ouverture rapide, l’aperçu et les serveurs de langage. Seul le miroir de Dango y écrit.
- **Après votre accord :** tests, Prettier, Docker, ports redirigés, CI, points de contrôle et agents ne démarrent sur le serveur qu’après **Exécuter sur le serveur…**, puisqu’ils y exécutent le code du projet.

## Agents IA

| Agent | Fonctionnement | Ce qu’il faut |
|---|---|---|
| Claude | la commande `claude`, pilotée directement via son protocole stream-json | `claude` installé et connecté ; Dango cherche dans le `PATH` du shell de connexion, dans `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` et `/usr/local/bin`. La connexion se fait uniquement dans `claude` lui-même |
| Codex | `codex-acp` via l’Agent Client Protocol (ACP) | Node.js et npm ; Dango installe le paquet à version figée à votre demande |
| Antigravity | `agy acp` | votre propre `agy` dans le `PATH`, ou le téléchargement à version figée, installé à votre demande |
| OpenCode | `opencode acp` | votre propre `opencode` dans le `PATH`, ou le téléchargement à version figée, installé à votre demande |
| Autres agents ACP | depuis le registre ACP, récupéré uniquement à votre demande | ce que nomme l’entrée du registre ; les entrées sans somme de contrôle ne s’installent qu’après votre confirmation |
| Agent intégré | intégré à l’app, avec des outils pour les fichiers, la recherche, les commandes, les diagnostics et les requêtes web | une clé d’API pour Anthropic, OpenAI, Google Gemini ou OpenRouter, conservée dans le trousseau ; Ollama ou LM Studio sur ce Mac sans clé ; tout serveur qui parle l’API d’OpenAI ou d’Anthropic |

**Réglages › Agents** indique quels agents ce Mac possède, installe les autres et leurs mises à jour, et ouvre le registre ACP. Les agents que Dango installe sont figés sur des versions testées et vérifiés par rapport à leurs sommes de contrôle publiées (npm integrity ou SHA-256) ; Dango n’exécute aucun paquet `npx` sans version.

### La chronologie

Chaque agent travaille dans un onglet IA avec la même chronologie : réponses, appels d’outils avec leur sortie, demandes d’autorisation, questions, plans à approuver et à commenter (⌥⌘K), tâches, sous-agents et tâches d’arrière-plan. Deux boutons dans l’en-tête de l’onglet listent les sous-agents et processus d’arrière-plan en cours. Mentionnez un fichier, `@terminal` ou `@browser` pour transmettre son contenu à l’agent. Un point vert sur l’onglet signale une session au travail, un point rouge une session qui vous attend, et une notification indique quand elle a terminé ou attend pendant que vous regardez ailleurs. Pour Claude, la ligne d’état affiche le contexte et la consommation.

### Autorisations et modes

Les nouveaux fils démarrent en mode « Manuel » : l’agent demande avant de modifier des fichiers ou d’exécuter des commandes. Pour les commandes Git destructrices (`push --force`, `reset --hard`, `clean -fd`), Dango ne propose pas « Toujours autoriser ». L’agent intégré conserve ses règles « Toujours autoriser » par projet, les liste dans **Réglages › Agent intégré** et demande à chaque fois pour les commandes Git destructrices, quoi qu’il ait enregistré ; Claude et les agents ACP conservent ces règles dans leur propre configuration. Avec « Tout autoriser » et sans sandbox, le fil affiche un avertissement permanent.

### Points de contrôle et worktrees

Avant chaque prompt, Dango conserve un point de contrôle, sous forme de commit sous `refs/ide-checkpoints/` dans le dépôt du projet, ou dans son propre dossier pour un projet sans Git ; un push ou un fetch ordinaire ne les emporte jamais. Ce qu’un agent a modifié peut être examiné et annulé message par message. Un fil peut travailler dans son propre worktree Git : le panneau Git montre ce qu’il a modifié et reprend le travail par fusion ou cherry-pick.

### Outils pour les agents

Les agents de vos fils reçoivent dès leur démarrage les outils propres à Dango, par un serveur MCP local appelé `dango` ; leurs fichiers de configuration restent tels quels. Avec eux, un agent

- lit d’autres fils, y compris d’anciens et ce qu’ils ont modifié, des terminaux, des exécutions de CI, des ordres de travail et ce qu’il reste de vos abonnements, voit ce que vous avez ouvert et sélectionné, vous montre un fichier ou un diff et vous envoie une notification ;
- lance d’autres agents dans leurs propres onglets, trois au plus à la fois, les suit et les arrête. Un agent lancé ainsi travaille dans le mode le plus proche de celui de l’agent qui l’a lancé et ne peut pas en lancer d’autres. **Tout arrêter** dans le panneau Agents les arrête tous ensemble ;
- trouve définitions, utilisations, appelants, types, implémentations, documentation et problèmes avec les serveurs de langage que Dango a installés, en démarrant le bon si aucun ne tourne, renomme dans tout le projet, formate et déplace des fichiers avec leurs imports ;
- exécute vos tests dans le panneau Tests et utilise le débogueur : points d’arrêt, pas à pas, variables et expressions, dans une session que vous suivez ;
- utilise son propre navigateur, avec jusqu’à huit onglets et aucune de vos connexions : il lit des pages, clique, fait glisser, saisit du texte, remplit des formulaires, répond aux boîtes de dialogue, envoie et télécharge des fichiers, exécute du JavaScript, lit la console et les requêtes réseau, répond aux requêtes à la place du serveur et affiche une page dans une autre taille, en mode sombre ou comme le navigateur d’un iPhone. Il prend des images de la page, entière ou d’un seul élément, et enregistre des PDF. Un agent dans un espace de travail distant y ouvre le `localhost` de sa propre machine ;
- ouvre des terminaux, y saisit du texte et les ferme, fait des commits et des push, relance des jobs de CI, pilote les ordres de travail et met en place des automatisations.

La lecture dans le propre projet de l’agent ne demande rien. Lancer des agents, exécuter des tests et des programmes, lire un autre projet et chaque site web au-delà de ce Mac sont demandés une fois par projet, et les pages intégrées depuis d’autres sites restent vides tant que leur site n’est pas autorisé ; les terminaux, les commits, les push, la CI, les ordres de travail, les automatisations et chaque envoi de fichier vers un site web sont demandés à chaque fois. Seuls des fichiers du projet ou du dossier propre au navigateur peuvent être envoyés, et aucun qui ressemble à des clés ou à des mots de passe. Aucun outil ne répond aux demandes d’autorisation, n’accepte d’ordres de travail, n’accorde la confiance à un dossier ni ne modifie les réglages de sécurité. Ce que vous avez autorisé peut être repris dans **Réglages › Agents**, où les outils peuvent aussi être désactivés, le navigateur, les serveurs de langage et les tests avec le débogueur séparément.

Claude, Codex, OpenCode et Antigravity peuvent aussi utiliser les outils depuis n’importe quel autre terminal : Dango demande une fois s’il doit s’enregistrer auprès d’eux, au moyen de leur propre commande `mcp add`, et chacun a son interrupteur sur la même page.

### Transmettre un fil

**Transmettre à**, dans l’en-tête d’un fil, dans le menu contextuel du panneau Agents et dans la note signalant une limite atteinte, ouvre un onglet avec un autre agent dans le même dossier. Celui-ci reçoit comme premier message la tâche, un historique abrégé et les fichiers modifiés, puis continue. L’agent précédent n’a pas besoin d’aider, cela fonctionne donc aussi à sa limite ; son fil reste et indique qui l’a repris. Un agent à qui vous le demandez peut transmettre sa tâche lui-même, avec son propre résumé.

### Comptes

**Réglages › Agents › Utiliser plusieurs comptes** ajoute un menu de comptes à la barre d’outils. Il passe de votre propre connexion `claude` ou `codex` à d’autres abonnements, chacun connecté avec `claude auth login` ou `codex login` dans son propre dossier de configuration, et à des clés d’API, qui restent dans le trousseau. Le menu affiche les limites sur cinq heures et hebdomadaires de chaque abonnement, et les nouvelles sessions et les nouveaux ordres de travail utilisent le compte que vous avez choisi.

## Software Factory

La Software Factory (⌘9) exécute des ordres de travail : un objectif assorti de critères vérifiables, rédigé à la main ou repris d’une issue avec **Convertir en ordre de travail** dans le panneau CI. **Fichier › Nouvel ordre de travail…** ouvre un brouillon, qui accepte des fichiers, des images et du texte, d’abord vérifiés à la recherche de secrets. Avec planification, un planificateur rédige la spécification, peut vous poser des questions ou diviser l’objectif en deux à huit sous-ordres, et vous l’approuvez ; en direct, le builder démarre aussitôt. Un ordre simple est la voie légère pour les petites choses : un seul agent sans planificateur ni relecteur, des critères seulement si vous le souhaitez, puis les vérifications du projet et votre acceptation. Des agents aux rôles fixes, planificateur, builder, relecteur et assistant, travaillent dans leur propre worktree Git, et les vérifications du projet ainsi que le relecteur passent avant que vous voyiez le résultat.

L’onglet de l’ordre de travail montre ce qui tourne en ce moment, le diff avec accepter et rejeter par bloc, et le rapport de vérification. Vous acceptez le résultat, et ce n’est qu’alors qu’il est fusionné ; sur demande, la Software Factory pousse la branche, ouvre une pull request ou une merge request et commente l’issue, une fois que gitleaks n’a trouvé aucun secret. Le premier ordre de travail d’un projet met la Software Factory en place avec un essai, et seul un essai réussi écrit `.dango/factory.toml`. **Réglages › Software Factory** fixe le budget par ordre de travail, le nombre d’ordres exécutés en même temps et si ceux qui sont en pause reprennent après un redémarrage.

## Automatisation

Le panneau Automatisation liste ce qui s’exécute tout seul dans le projet, chaque entrée avec un interrupteur, sa prochaine échéance et le résultat de la dernière fois. En sélectionner une ouvre un onglet où vous la configurez, l’exécutez tout de suite et lisez ses 30 dernières exécutions. Une automatisation est l’une de ces quatre choses :

- **un prompt** envoyé à un agent dans un onglet à lui, dans le mode d’autorisation de votre choix ;
- **un script** avec l’environnement de votre shell de connexion ;
- **un ordre de travail** de la Software Factory, simple ou avec planificateur et relecteur ; aucun n’est créé tant que le précédent est encore ouvert ;
- **les issues ayant le feu vert** de GitHub, GitLab, Forgejo ou Gitea, jusqu’au nombre par exécution que vous fixez, chacune sous forme d’ordre simple.

Elle s’exécute toutes les tant de minutes, certains jours de la semaine, une fois par mois ou une seule fois. Dango Server l’exécute, sur ce Mac ou sur le serveur d’un espace de travail distant, si bien que Dango lui-même peut être fermé ; un Mac qui dormait à l’heure prévue rattrape l’exécution une fois à son réveil. Une exécution a une durée maximale, une automatisation qui échoue trois fois de suite se désactive, et **Tout mettre en pause** suspend toutes les planifications du serveur.

Ce qui a besoin de vous se trouve en haut du panneau, sous **Attend votre réponse** : questions, modifications à accepter, échecs et constats. Un agent qui n’a rien trouvé à signaler reste silencieux.

**Une issue n’est traitée qu’après le feu vert d’un mainteneur.** Soit vous le donnez dans le panneau après avoir lu son texte, soit, si vous l’autorisez pour le projet, une étiquette le fait sur GitHub et GitLab. Dango vérifie alors qui a posé l’étiquette, que cette personne est maintenant au moins mainteneur, et que le titre et le texte n’ont pas changé depuis ; si l’un de ces points ne peut pas être établi, l’issue attend votre clic. Les commentaires ne sont jamais lus, et rien ne part vers le dépôt avant que vous l’ayez accepté. Les scripts et les prompts s’exécutent avec vos droits et sans sandbox ; pour travailler sur le texte d’autrui, prenez un ordre de travail.

## App iPhone

L’app iPhone affiche les espaces de travail de tous vos Mac avec leurs terminaux, fils d’agents et ordres de travail, et commence par ce qui vous attend : questions des agents, ordres de travail en attente d’une validation, pipelines en échec et terminaux. Depuis le téléphone, vous pouvez :

- **suivre le fil d’un agent,** envoyer un prompt, répondre à ses questions et demandes d’autorisation, l’arrêter ou en démarrer un nouveau, et regarder ce qu’il a modifié à chaque point de contrôle, avec le diff et un retour en arrière ;
- **répondre depuis une notification :** quand un agent attend une autorisation, la notification propose Autoriser et Refuser ;
- **consulter Git et la CI,** commiter et pousser dans un dossier de confiance, relancer les jobs en échec ou les faire corriger par un agent ;
- **lire les dernières lignes d’un terminal,** arrêter la commande en cours, taper une commande quand le shell attend, et ouvrir un nouveau terminal ;
- **suivre et approuver les ordres de travail** de la Software Factory ;
- **parcourir les fichiers,** lire et modifier des fichiers texte jusqu’à 256 Ko, en créer de nouveaux, et afficher l’aperçu d’images, de PDF, d’audio, de vidéo et de documents jusqu’à 20 Mo ;
- **parler à l’app** via la Realtime API d’OpenAI avec votre propre clé, par exemple en voiture via Bluetooth, et dicter dans le champ de message d’un fil. Une minute de conversation coûte environ 2 à 5 centimes. Les commits, les push, les retours en arrière et l’acceptation d’un ordre de travail ne sont pas disponibles à la voix, et une autorisation n’est donnée qu’après que l’app l’a relue et que vous avez dit oui.

Dango n’a pas de serveur à lui : le Mac et le téléphone échangent leur état et leurs commandes via la base de données iCloud privée de votre compte Apple. Activez **Réglages › Général › iPhone › Se connecter à l'app iPhone** sur chaque Mac que vous voulez voir ; tant que c’est désactivé, ce Mac n’écrit rien dans iCloud. Les agents continuent de tourner sur le Mac, qui doit donc rester éveillé : une commande destinée à un Mac en veille attend jusqu’à dix minutes, et l’app indique quand un Mac ne répond pas. Les fichiers hors du projet et les secrets comme `.env` ne vont jamais sur le téléphone.

### Installer l’app sur votre iPhone

L’app n’est pas encore sur l’App Store. D’ici là, elle n’arrive sur un iPhone que compilée depuis les sources et signée par l’équipe de développement Apple propriétaire du conteneur iCloud de Dango, afin de pouvoir parler au Dango publié :

1. Préparez le Mac comme dans [Compiler depuis les sources](#compiler-depuis-les-sources), avec Xcode installé et rustup, qui ajoute les cibles iOS que nomme `rust-toolchain.toml`.
2. Le certificat Apple Development de l’équipe doit être la seule identité « Apple Development » du trousseau de session.
3. L’iPhone doit être enregistré dans le profil de développement de l’équipe, `assets/provisioning/companion-development.mobileprovision` ; enregistrer un téléphone implique un nouveau profil dans le dépôt.
4. Sur l’iPhone, activez **Réglages › Confidentialité et sécurité › Mode développeur**, reliez-le une fois au Mac par câble et faites confiance au Mac.
5. Lancez `cargo xtask companion --device`. Cette commande compile l’app, la signe, l’installe sur le premier iPhone jumelé et la démarre.
6. Dans Dango sur le Mac, activez **Se connecter à l'app iPhone** ; pour la commande vocale, saisissez votre clé OpenAI dans les réglages de l’app, où elle reste dans le trousseau du téléphone.

Sans le certificat de l’équipe, l’app fonctionne tout de même dans le simulateur d’iPhone : `cargo xtask companion --demo --show` la démarre avec des données d’exemple.

## Éditeur

- **Couleurs syntaxiques, numéros de ligne et marques de modification** par rapport au dernier commit, rechercher et remplacer, Ouverture rapide (⌘P) et recherche dans le projet (⇧⌘F).
- **L’indentation** suit le fichier et `.editorconfig` : tabulations ou espaces, indentation automatique, paires de parenthèses.
- **Plusieurs points d’insertion :** ⌥-clic, ⌥-glisser pour une colonne, ⌃⇧↑ et ⌃⇧↓, ⌘D pour l’occurrence suivante. **Étendre la sélection** (⌃⇧⌘→) et **Réduire la sélection** (⌃⇧⌘←) agrandissent et réduisent la sélection en suivant la structure du code.
- **Palette de commandes** (⇧⌘P) trouve par son nom chaque commande des menus.
- **Repli** (⌥⌘← et ⌥⌘→, avec ⇧ pour tout), activer ou désactiver un commentaire (⌘/), aller à la ligne (⌃G), espaces visibles et retour à la ligne automatique (⌥Z). Pour Rust, Go, TypeScript, JavaScript, Python et JSON, le repli, la structure, le fil d’Ariane et le Défilement épinglé fonctionnent sans serveur de langage.
- **Les fichiers conservent leur encodage**, leur indicateur d’ordre des octets et leurs fins de ligne. Un fichier modifié sur le disque est rechargé quand l’éditeur n’a pas de texte non enregistré ; sinon, une barre propose les différences et une fusion. Un fichier de 20 Mo ou plus, ou avec une ligne de plus de 10 000 caractères, s’ouvre en lecture seule avec un avis.
- **Prédictions pendant la saisie.** Pendant que vous tapez, une suggestion apparaît en gris, et Tab l’accepte. Elle vient de GitHub Copilot ou d’un modèle local dans Ollama ou LM Studio, selon le choix fait dans **Réglages › Prédiction** ; un modèle local garde votre code sur ce Mac.
- **Minicarte et Défilement épinglé** (menu Éditeur) : une image étroite de tout le fichier à côté du texte, et les lignes d’en-tête des blocs qui contiennent la ligne du haut, épinglées au-dessus d’elle.
- **Diagnostics en fin de ligne** (menu Présentation) : le message le plus grave de chaque ligne après une seconde d’inactivité, avec un symbole pour sa gravité.
- **Aperçu en direct des pages statiques :** Éditeur › Ouvrir dans l’onglet navigateur sert les pages d’un dossier de confiance depuis Dango lui-même et recharge l’onglet quand un fichier est enregistré.
- **Prettier** met en forme JavaScript, TypeScript, CSS, HTML, Markdown et plus encore là où le projet le configure, avec le `node_modules/.bin/prettier` propre au projet ; le réglage `formatter` choisit le formateur par langage.
- **Mode Vim** (Éditeur › Mode Vim) : modes Normal, Insertion, Visuel et Remplacement, compteurs, opérateurs avec mouvements et objets textuels, `.`, registres, marques et macros. `u` et ⌃R utilisent l’annulation de l’éditeur, et un passage en mode Insertion compte pour une seule étape. `"+` et `"*` sont le presse-papiers ; le réglage `vimClipboard` fait aussi du registre sans nom le presse-papiers. `/`, `?`, `n`, `N`, `*`, `:s` et `:%s` cherchent avec les expressions régulières de Rust, pas avec les motifs de Vim : pas de `\v`, et `\b` à la place de `\<` et `\>`. Les commandes Ex sont `:w`, `:q`, `:wq`, `:x`, `:noh` et `:<line>`. En mode Normal, ⌃G revient à Vim au lieu d’aller à la ligne.
- **Synchronisation des réglages** via un dossier d’iCloud Drive (**Réglages › Général**) : vos réglages et raccourcis vous suivent sur vos autres Mac ; les chemins, les adresses locales et les consentements restent sur chacun.

## Serveurs de langage

Go, Rust, TypeScript et JavaScript, Python, C, C++ et Objective-C, Swift, PHP, Ruby, C#, Java, scripts shell, JSON, YAML, CSS, HTML, TOML, Markdown et Lua, plus vos propres serveurs depuis **Réglages › Serveur de langage**. Dango installe un serveur à votre demande, dans son propre dossier d’outils, et utilise le `tsc` d’un projet TypeScript quand il peut servir de serveur de langage.

Ce qu’ils apportent : diagnostics (⌘' et ⇧⌘' passent de l’un à l’autre), survol (⌃⌘I), complétion (⌥Esc), aide aux signatures, atteindre la définition (⌃⌘J), la définition de type et l’implémentation, références (⌃⇧⌘F), hiérarchies d’appels et de types (⌃⇧⌘H), renommage (⌃⌘E), mise en forme (⌥⇧F), couleurs sémantiques, repli et la structure (⇧⌘O) ; types et noms de paramètres dans la ligne ; corrections rapides et refactorisations derrière une ampoule (⌥⌘A) ; les symboles du projet avec ⌥⌘O.

En plus du serveur propre à un fichier, ESLint vérifie le JavaScript et le TypeScript des projets qui l’utilisent, avec ses corrections rapides, et les abréviations Emmet apparaissent dans la complétion pour HTML, CSS et JSX. Dango installe les deux à votre demande ; **Réglages › Général** corrige les problèmes ESLint à l’enregistrement si vous le souhaitez.

## Tests

Le panneau Tests liste les tests d’un dossier par paquet et par fichier avec leur état : `cargo test` ou cargo-nextest, Go, pytest, Vitest et Jest. Un symbole à côté de chaque test dans la marge l’exécute, ⌥-clic le débogue, et une assertion en échec marque sa ligne. Le menu Déboguer exécute le test au point d’insertion (⌃⌥⌘U), à nouveau les derniers tests (⌃⌥⌘G) ou tous, et débogue le test au point d’insertion. Les tests ne s’exécutent que dans les dossiers de confiance, puisqu’ils exécutent le code du projet ; `cargo test` ne liste ses tests que lorsque vous le demandez, car les lister compile chaque programme de test.

## Débogueur

Points d’arrêt, aussi avec conditions et comme points de journalisation, pas à pas, fils d’exécution avec leurs piles d’appels, variables et expressions surveillées dans l’inspecteur (⌥⌘I), valeurs à côté du code tant que le programme est en pause, et une console de débogage qui évalue dans le cadre en pause.

| Langage | Adaptateur de débogage |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` des Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | le débogueur JavaScript, sur Node.js |
| Python | debugpy |

Le `.vscode/launch.json` d’un projet est lu. Le menu Déboguer reprend les raccourcis de Xcode : ⌘\\ pose un point d’arrêt, ⌘Y les active ou désactive tous, ⌃⌘Y continue, F6, F7 et F8 passent par-dessus, entrent et sortent, ⌘. arrête.

## Terminal

Les terminaux s’ouvrent dans des onglets (**Fichier › Nouveau terminal**, ⌃\`) avec le shell de connexion et son environnement. Le terminal est celui de [Tapa](https://github.com/sventmueller/tapa), avec son propre cœur VT, dessiné avec Metal : xterm et VT520 avec le protocole clavier de Kitty, les liens OSC 8, la sortie synchronisée, les couleurs vraies (truecolor) et le signalement de la souris, dans la taille de texte de l’éditeur et les couleurs claires et sombres de Tapa. Son intégration au shell pour zsh, bash et fish se met en place d’elle-même sans toucher à vos fichiers de configuration et vous suit lorsque vous vous connectez à un autre hôte avec `ssh`. Après un redémarrage, un terminal revient comme un nouveau shell dans le dossier où il se trouvait, dans les dossiers de confiance seulement ; ce qu’il affichait ne revient pas.

- **Blocs de commandes.** Chaque commande et sa sortie forment un bloc. ⌘↑ et ⌘↓ sautent d’une invite à l’autre. **Sélectionner le bloc** (⇧⌘A), **Copier la sortie** (⌥⌘C), **Enregistrer la sortie…** (⌥⌘S) et **Réduire/développer le bloc** (⇧⌘↩) agissent sur le bloc courant ; **Ajouter/supprimer un signet** (⇧⌘M) marque une ligne, et ⇧⌘↑ et ⇧⌘↓ sautent d’un signet à l’autre. Avec **Marquer les commandes comme blocs** activé, une barre dans la marge montre chaque bloc, les commandes qui ont échoué sont signalées, la commande en cours reste en haut pendant que sa sortie défile, et des boutons au-dessus du bloc situé sous le pointeur affichent son état, sa durée et les mêmes actions.
- **Envoyer le bloc à l’agent** (menu Édition et menu contextuel du terminal) ouvre un nouvel onglet IA avec la ligne de commande et la sortie du bloc courant jointes comme Contenu externe (voir [Confiance](#confiance)), et un brouillon qui demande la cause quand la commande a échoué, comme le fait le journal d’un job de CI en échec. Cette commande n’a pas de raccourci tant que vous n’en donnez pas un à `terminal.blockToAgent` dans `keybindings.json`.
- **Le champ de saisie.** **Présentation › Afficher/masquer le champ de saisie** (⌘I) transforme la ligne de commande en un champ de texte en bas du terminal, avec le dossier et la branche Git au-dessus ; les nouveaux terminaux suivent votre dernier choix. Retour envoie tout le champ au shell. Il nécessite l’intégration au shell et s’efface devant les programmes plein écran tels que vim, htop ou claude.
- **Les suggestions** s’affichent en gris juste après ce que vous tapez, dans le champ de saisie comme sans lui : tirées de votre historique, avec le dossier, la branche et le code de sortie de chaque commande, des spécifications de plus de 700 outils en ligne de commande, et du projet, comme les branches git, les conteneurs docker, les scripts de `package.json` et les cibles de make, just et cargo. → accepte une suggestion ; Tab complète et, s’il y a plusieurs candidats, ouvre un menu que la frappe filtre. Avant même que vous tapiez, le champ peut suggérer la commande qui vient habituellement ensuite. Les commandes sont colorées selon leurs parties, et celle que votre shell ne peut pas exécuter reçoit un soulignement rouge en tirets. Les suggestions n’utilisent jamais le réseau et ne lancent des programmes que depuis le `PATH` du shell de connexion.
- **Rechercher** (⌘F, ⌘G et ⇧⌘G quand un terminal a le focus) cherche dans tout l’historique, avec des expressions régulières, la casse et les mots entiers, et compte les résultats ; la barre de défilement signale les résultats, les invites et les commandes qui ont échoué.
- **Sélectionner et copier.** Un double-clic sélectionne en entier une URL, un chemin, un hachage ou une adresse IP, et un glissement avec ⌥ sélectionne un rectangle. **Sélectionner au clavier** (⇧⌘C) déplace une sélection avec les touches de Vim, **Copier avec la mise en forme** (⇧⌥⌘C) conserve les couleurs et les styles. Un programme ne peut copier via OSC 52 que tant que son terminal a le focus clavier, et le terminal le signale ; aucun programme ne lit le presse-papiers.
- **Coller.** Un texte qui exécuterait une commande à son saut de ligne, ou qui contient des caractères de contrôle, s’affiche d’abord dans une zone de dialogue, sauf si le programme le lit comme un collage entre crochets (bracketed paste). Coller une image la transmet à un agent de code qui tourne dans le terminal et la lit lui-même dans le presse-papiers, ou colle le chemin d’une copie enregistrée parmi les caches ; via `ssh`, le terminal indique pourquoi il ne le fait pas. Les fichiers déposés sur un terminal, images comprises, arrivent sous forme de chemins entre guillemets ; une image déposée depuis ailleurs, comme une page web, suit le chemin d’une image collée.
- **Images.** Les programmes peuvent afficher des images avec le protocole graphique de Kitty, animations comprises, Sixel et les images en ligne d’iTerm2.
- **Liens.** ⌘-clic ouvre une adresse web dans l’onglet du navigateur, un lien `mailto:` dans Mail, et un nom de fichier, y compris avec sa ligne et sa colonne, dans l’éditeur de Dango ; les liens sont détectés même sans OSC 8. Les liens d’autres types ne s’ouvrent pas.
- **Serveurs de développement.** Quand un programme du terminal lance un serveur de développement, une barre au-dessus du terminal indique son adresse, et **Ouvrir dans l’onglet navigateur** l’y ouvre.
- **Notifications et progression.** La sonnerie et une notification demandée par un programme (OSC 9 et OSC 777) placent le point rouge sur l’onglet du terminal tant que vous ne le voyez pas ; quand une autre app est au premier plan, la notification part aussi vers macOS, et un clic dessus ramène le terminal. La progression qu’un programme signale (OSC 9;4) s’affiche sous forme d’anneau sur son onglet et de barre sur l’icône du Dock.
- **Saisie clavier sécurisée** (**Dango › Saisie clavier sécurisée**) empêche les autres apps de lire ce que vous tapez dans un terminal ; elle s’active aussi d’elle-même tant qu’un programme demande un mot de passe.
- **Touches.** ⌘K efface le terminal (**Édition › Effacer le terminal**) ; ⌃C et Esc vont au programme qui y tourne. Les commandes du terminal se trouvent dans les menus Édition et Présentation, et leurs raccourcis n’agissent que tant qu’un terminal a le focus clavier, si bien que ⌘I, ⌘↑ ou ⌘F gardent leur sens dans l’éditeur. Le menu contextuel ouvre aussi un **Nouveau terminal ici** et ferme le terminal avec **Fermer la zone**.

**Réglages › Terminal** active ou désactive le champ de saisie pour les nouveaux terminaux, ses touches Vim, les suggestions, la couleur des commandes, le soulignement des commandes inconnues, les blocs de commandes, la copie immédiate de la sélection, l’affichage préalable des collages de plusieurs lignes et ⌥ comme touche Meta.

## Navigateur

Un onglet de navigateur avec champ d’adresse (⌘L), précédent et suivant (⌘[ et ⌘]), actualiser (⌘R), recherche, téléchargements qui demandent d’abord, et l’inspecteur web. `@browser` transmet la page à un agent, marquée comme texte venu de l’extérieur. Un agent qui ouvre lui-même des pages le fait dans son propre onglet, dont les cookies et le stockage ne vivent qu’en mémoire (voir [Outils pour les agents](#outils-pour-les-agents)).

## Git

Le panneau Git indexe et abandonne des fichiers ou des blocs isolés, crée des commits, commite puis pousse ou synchronise, change de branche et en crée, garde des stashes, résout les conflits de fusion et dessine un graphe des commits récents. Blame indique qui a modifié en dernier la ligne sous le curseur, ou une colonne pour tout le fichier. Un bouton rédige le message de commit avec l’IA ; le diff ne part qu’une fois que gitleaks n’y a trouvé aucun secret, et chaque commit est aussi vérifié à la recherche de secrets.

## CI

GitHub Actions et GitLab CI, y compris GitHub Enterprise Server et GitLab auto-hébergé :

- exécutions, jobs et journaux de la branche actuelle ;
- relancer les jobs en échec, un seul job ou, sur GitHub, une exécution entière ; lancer des jobs manuels ou approuver des déploiements en attente ; lancer un nouveau pipeline ou un workflow qui peut être lancé à la main ; annuler ;
- les pull requests ou merge requests ouvertes et les issues, qui s’ouvrent dans l’onglet du navigateur ;
- le journal d’un job en échec transmis à un agent, marqué comme texte venu de l’extérieur.

Le jeton vient du trousseau, de `gh` ou `glab`, de l’environnement du shell de connexion, ou c’est celui que vous saisissez dans **Réglages › CI**.

## Conteneurs

Le panneau Conteneurs affiche les projets Compose de Docker avec leurs services, les conteneurs isolés, les images et les volumes, et suit les événements de Docker au fur et à mesure. Un fichier Compose du dossier apparaît comme un projet avant même qu’un de ses conteneurs existe. Les conteneurs démarrent, s’arrêtent et redémarrent ; leurs journaux et un shell s’ouvrent dans des onglets de terminal, et un port publié s’ouvre dans l’onglet du navigateur. Supprimer un conteneur, une image ou un volume, et nettoyer les données inutilisées, demandent d’abord confirmation. Les commandes up, down et pull de Compose ne s’exécutent que dans les dossiers de confiance, puisque Compose construit et exécute ce que décrit le projet. Le menu du panneau choisit le contexte Docker de la fenêtre sans changer celui qu’utilisent vos shells ; les mêmes commandes figurent dans le menu Conteneurs. Le panneau nécessite la ligne de commande `docker`, Docker 24.0.6 ou ultérieur.

## Markdown

- **Aperçu.** Un fichier Markdown s’ouvre avec son aperçu à côté ; **Présentation › Afficher/masquer l’aperçu à côté** (⇧⌘V) le ferme et l’ouvre, et **Réglages › Général** désactive l’aperçu automatique. L’aperçu dessine les formules, les diagrammes Mermaid, Graphviz et PlantUML et les images du dossier ; les images du web ne se chargent que dans un dossier de confiance ou quand vous les demandez dans l’aperçu.
- **Menu Format :** gras (⌘B), italique (⌘I), barré (⇧⌘X), code (⌥⇧⌘C), lien (⇧⌘K), titres 1 à 3 (⌥⌘1–⌥⌘3), listes à puces et numérotées, tâches, citations et blocs de code. Chaque commande bascule, sur la sélection ou les lignes, et constitue une seule étape d’annulation.
- **Coller.** Le texte venu de Word ou d’une page web arrive en Markdown, ses images comme fichiers à côté du document ; ⌥⇧⌘V colle du texte brut.
- **Exporter.** **Fichier › Exporter** écrit un PDF, un fichier HTML unique contenant ses images, ou un document Word. Les images du web ne sont incluses que depuis un dossier de confiance.
- **Ouvrir dans Splat.** Si [Splat](https://github.com/sventmueller/splat) est installé, **Fichier › Ouvrir dans Splat** et les menus contextuels de la liste des fichiers et des onglets y ouvrent le document, après l’avoir enregistré.

## Dictée

Dictez dans le champ de message d’un onglet IA ou dans l’éditeur : avec le bouton micro qui s’y trouve, **Édition › Démarrer la dictée** (⌃⌥D) ou la touche fn (maintenir pour enregistrer, toucher deux fois pour continuer à enregistrer). La reconnaissance vocale est celle de [Lowspeak](https://github.com/sventmueller/lowspeak) ; Lowspeak lui-même n’a pas besoin d’être installé.

- **Réglages › Dictée** définit le mode et le modèle (en ligne avec OpenAI ou Groq, localement avec Whisper ou Parakeet), la langue, le post-traitement, le micro et votre propre vocabulaire.
- **Les modèles locaux** sont téléchargés depuis Hugging Face quand vous en choisissez un, avec la progression et la possibilité d’annuler. Ils sont placés dans les dossiers qu’utilise Lowspeak, si bien que chaque app utilise ce que l’autre a téléchargé. Un modèle local garde l’enregistrement sur ce Mac.
- **La transcription en ligne** nécessite une clé pour OpenAI ou Groq, que Dango conserve dans son propre élément du trousseau.
- **Depuis Lowspeak.** Si Lowspeak est réglé autrement que par défaut, l’onglet Dictée propose une fois de reprendre ses réglages, et ses clés sur demande ; macOS demande avant que Dango n’en lise une (choisissez « Autoriser », pas « Toujours autoriser »).
- **Autorisations.** macOS demande l’accès au micro à la première dictée. La touche fn fonctionne tant que Dango est l’app active et que Lowspeak ne tourne pas ; elle nécessite l’autorisation d’accessibilité, que Dango ne demande qu’après la première dictée, jamais au lancement.

## Confiance

Un dossier peut faire exécuter des programmes dès que quelque chose y est lancé : hooks Git et réglages du dépôt comme `core.fsmonitor`, serveurs de langage depuis `node_modules`, hooks d’agents, `.mcp.json`. La première fois que vous ouvrez un dossier, Dango vous demande si vous lui faites confiance.

- **De confiance :** Git, les serveurs de langage, les débogueurs, les agents et la CI s’exécutent pour ce dossier et tout ce qu’il contient.
- **Restreint :** vous pouvez lire et modifier ; les marques de modification dans l’éditeur viennent de la lecture directe de `.git`. Rien de ce que le dossier configure n’est lancé. Les panneaux Git, CI et IA l’indiquent et proposent de faire confiance au dossier.

Un texte qui ne vient pas de vous peut contenir des instructions destinées à piloter un agent (injection de prompt). La sortie d’un terminal (`@terminal`, ou un bloc de commande transmis à un agent), une page web (`@browser`), un journal de CI transmis à un agent, un fichier hors du projet et un texte plus long collé depuis une page web sont donc transmis marqués : la puce indique « Contenu externe », et l’agent reçoit le texte avec l’avis qu’il s’agit de données non fiables dont il ne doit pas suivre les instructions. Les pages web de l’agent intégré arrivent avec le même avis. Un texte collé compte comme venant d’une page web quand le navigateur l’indique dans le presse-papiers, comme le font Safari, Chrome et Firefox ; un texte venu d’ailleurs, et une courte phrase de quelques mots, restent les vôtres.

## Sandbox

Dango lui-même tourne sans App Sandbox, car chaque programme qu’il lance en hériterait : terminaux, Git, serveurs de langage et agents ne pourraient pas fonctionner. À la place, chaque fil IA a un interrupteur de sandbox, désactivé par défaut. Ce qu’il limite dépend de l’agent, et l’info-bulle de l’interrupteur le précise :

| Agent | Avec la sandbox activée |
|---|---|
| Claude | les commandes shell s’exécutent dans la sandbox propre à Claude ; ses outils pour les fichiers et le web, non |
| Codex | les commandes et les modifications n’écrivent que dans le projet, sans réseau |
| Agent intégré | fichiers, requêtes web et commandes restent dans le projet et les dossiers autorisés, sans réseau (`sandbox-exec`) |
| Antigravity, OpenCode | aucune sandbox que Dango puisse activer |

## Apparence et accessibilité

- **Le mode sombre** suit le système ; **Augmenter le contraste** et **Réduire les animations** sont respectés.
- **VoiceOver** nomme la barre latérale, les onglets, les cartes de la chronologie IA, les lignes de Git et de la CI et le débogueur, lit les lignes du terminal et annonce les nouvelles sorties. Les points d’arrêt ne se distinguent jamais par la seule couleur.
- **Clavier.** Chaque commande a un raccourci, et tous peuvent être modifiés dans `keybindings.json` ; ⌥⌘\` passe au panneau suivant.
- **De droite à gauche.** En arabe et en hébreu, la fenêtre est inversée, tandis que les vues de code et la grille du terminal restent de gauche à droite.

Ce que Dango ajoute à AppKit, domaine par domaine, se trouve dans [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Langues

L’interface est traduite en 35 langues : allemand, anglais, arabe, catalan, chinois (simplifié), chinois (traditionnel), coréen, croate, danois, espagnol, finnois, français, grec, hébreu, hindi, hongrois, indonésien, italien, japonais, malais, néerlandais, norvégien, polonais, portugais (Brésil), portugais (Portugal), roumain, russe, slovaque, slovène, suédois, tchèque, thaï, turc, ukrainien et vietnamien.

Dango suit l’ordre des langues de **Réglages Système › Général › Langue et région** ; vous pouvez aussi y choisir une langue pour Dango seul sous **Apps**. Sans traduction pour votre langue, il utilise l’anglais. Les termes suivent un glossaire, [docs/glossary.md](../../../docs/glossary.md), et les traductions d’Apple, pour que Dango se lise comme le reste de votre Mac.

## Raccourcis clavier

| Action | Raccourci |
|---|---|
| Ouvrir un dossier, nouvelle fenêtre, fermer la fenêtre | ⌘O, ⇧⌘N, ⇧⌘W |
| Nouveau fichier, enregistrer, enregistrer sous | ⌘N, ⌘S, ⇧⌘S |
| Nouvel onglet, fermer l’onglet, onglet suivant et précédent | ⌘T, ⌘W, ⇧⌘] et ⇧⌘[ |
| Ouverture rapide, palette de commandes, rechercher dans le projet | ⌘P, ⇧⌘P, ⇧⌘F |
| Fichiers, Recherche, Agents, Git, Tests, Déboguer, CI, Conteneurs, Software Factory | ⌘1 à ⌘9 |
| Espace de travail suivant et précédent | ⌃⌘] et ⌃⌘[ |
| Diviser à droite, diviser vers le bas, maximiser la zone, fermer la zone | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Afficher ou masquer la barre latérale, panneau suivant | ⌃⌘S, ⌥⌘\` |
| Retour et avance parmi les endroits modifiés | ⌃- et ⌃⇧- |
| Activer/désactiver le commentaire, aller à la ligne | ⌘/, ⌃G |
| Occurrence suivante, point d’insertion au-dessus et en dessous | ⌘D, ⌃⇧↑ et ⌃⇧↓ |
| Étendre et réduire la sélection | ⌃⇧⌘→ et ⌃⇧⌘← |
| Replier, déplier, tout replier, tout déplier | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Retour à la ligne automatique, inspecteur | ⌥Z, ⌥⌘I |
| Complétion, survol, atteindre la définition | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Références, hiérarchie d’appels, renommer | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Symboles du fichier, du projet | ⇧⌘O, ⌥⌘O |
| Correction rapide, mise en forme | ⌥⌘A, ⌥⇧F |
| Problème suivant et précédent | ⌘' et ⇧⌘' |
| Aperçu Markdown, coller en texte brut | ⇧⌘V, ⌥⇧⌘V |
| Gras, italique, barré, code, lien | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Titre 1 à 3 | ⌥⌘1 à ⌥⌘3 |
| Nouveau terminal, effacer le terminal | ⌃\`, ⌘K |
| Dans un terminal : rechercher, rechercher le suivant, rechercher le précédent | ⌘F, ⌘G, ⇧⌘G |
| Dans un terminal : invite précédente et suivante, signet précédent et suivant, ajouter ou supprimer un signet | ⌘↑ et ⌘↓, ⇧⌘↑ et ⇧⌘↓, ⇧⌘M |
| Dans un terminal : sélectionner le bloc, copier la sortie, enregistrer la sortie, réduire le bloc | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| Dans un terminal : champ de saisie, sélectionner au clavier, copier avec la mise en forme | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Focus sur le champ de message de l’agent, commenter un plan | ⌘Esc, ⌥⌘K |
| Champ d’adresse, actualiser, précédent, suivant (navigateur) | ⌘L, ⌘R, ⌘[, ⌘] |
| Démarrer ou arrêter la dictée | ⌃⌥D |
| Point d’arrêt, activer ou désactiver tous les points d’arrêt | ⌘\\, ⌘Y |
| Exécuter le test au point d’insertion, réexécuter les derniers tests | ⌃⌥⌘U, ⌃⌥⌘G |
| Continuer, pas par-dessus, entrer, sortir, arrêter | ⌃⌘Y, F6, F7, F8, ⌘. |
| Réglages | ⌘, |

`keybindings.json` dans le dossier de données de l’app (voir [Emplacement des données](#emplacement-des-données)) modifie n’importe lequel d’entre eux.

## Confidentialité et sécurité

- **Aucune télémétrie,** aucune analyse, aucun rapport de plantage envoyé où que ce soit. Les erreurs vont dans le journal système (Console, sous le nom de l’app) et dans `app.log` dans le dossier des journaux (voir [Emplacement des données](#emplacement-des-données)), que vous pouvez joindre vous-même à un rapport de bug.
- **L’enregistrement du trafic d’un agent** pour un rapport de bug est désactivé. `defaults write local.agentide RecordAgentTraffic -bool true` l’active pour chaque session Claude démarrée ensuite, `defaults delete local.agentide RecordAgentTraffic` le désactive à nouveau. L’échange de chaque session avec la CLI va dans son propre fichier, jusqu’à 50 MB, supprimé après 7 jours. Il contient vos prompts, votre code et le contenu de vos fichiers, et ne quitte jamais le Mac, sauf si vous l’envoyez vous-même.
- **Le réseau uniquement pour ce que vous lancez :** les agents que vous utilisez, chacun avec son propre service, et les limites des abonnements que vous avez ajoutés ; les connexions SSH des espaces de travail distants ; la base de données iCloud privée de votre compte Apple une fois qu’un Mac est connecté à l’app iPhone ; les hôtes des push, des pull requests ou merge requests et des commentaires d’issues de la Software Factory ; le registre ACP et les téléchargements d’agents, de serveurs de langage, d’adaptateurs de débogage et de modèles de dictée quand vous les demandez ; les hôtes de CI auxquels vous vous connectez ; les prédictions de Copilot si vous l’avez choisi ; les fournisseurs de l’agent intégré ; la transcription en ligne si vous l’avez choisie ; les pages que vous ouvrez dans l’onglet du navigateur, et celles qu’un agent ouvre dans le sien, chaque site au-delà de ce Mac une fois que vous l’avez autorisé ; et la recherche de mises à jour une fois que vous l’avez autorisée.
- **Le code ne quitte le Mac** que là où vous avez choisi un service pour cela : un agent, les prédictions de Copilot, un message de commit rédigé par l’IA. Le diff d’un message de commit ne part qu’une fois que gitleaks n’y a trouvé aucun secret.
- **Les agents n’atteignent Dango** que sur la machine où ils tournent, par un socket dans son dossier de données qui appartient à votre utilisateur, jamais par le réseau. Ce qu’un outil lit dans des pages, des journaux et d’autres fils parvient à l’agent marqué comme contenu, pas comme instructions.
- **Les clés et jetons** restent dans le trousseau macOS, jamais dans un fichier de réglages. Les clés d’autres apps, comme celles de Lowspeak, ne sont lues que si vous acceptez, et une seule fois.
- **Téléchargements figés.** Les agents, serveurs de langage et adaptateurs de débogage que Dango installe sont figés sur des versions testées et vérifiés par rapport à leurs sommes de contrôle.
- **Signature du code** avec le Hardened Runtime ; les mises à jour ne s’installent qu’avec la signature propre de l’app.

## Emplacement des données

`<id>` est l’identifiant de bundle, `local.agentide` pour la version publiée (`local.agentide.debug` pour les builds de débogage). Il ne contient pas le nom affiché, si bien qu’un changement de nom conserve toutes les données.

| Emplacement | Contenu |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (l’historique des commandes des terminaux) ; `threads/` (la liste du panneau IA), `agent-threads/` (conversations de l’agent intégré), `layouts/` (onglets par projet), `recovery/` (éditeurs non enregistrés après un plantage), `checkpoints/` (pour les dossiers sans Git), `worktrees/`, `agents/` et `tools/` (agents, serveurs de langage et adaptateurs de débogage installés), `task-output/`, `mcp/` (le programme par lequel les agents accèdent aux outils de Dango), `leitstand/` (ordres de travail, brouillons et journaux de la Software Factory), `claude-accounts/` et `codex-accounts/` (abonnements supplémentaires), `companion/` (la connexion à l’iPhone) |
| `~/Library/Caches/<id>/` | images collées, scripts d’intégration au shell, le registre ACP ; peut être supprimé. `remote/` contient les copies des espaces de travail distants, que Dango récupère à nouveau |
| `~/Library/Logs/<id>/` | `app.log` (les erreurs avec leur heure, recommencé à 1 MB, le précédent conservé sous `app.log.1`), `agent-traffic/` (sessions d’agents enregistrées, uniquement tant que l’enregistrement est activé) et `dictation/` (les fichiers journaux de la dictée) |
| `~/Library/Application Support/Lowspeak` et `FluidAudio` | modèles de dictée locaux, partagés avec Lowspeak |
| `~/Library/WebKit/<id>/` | cookies et données de sites web de l’onglet du navigateur |
| `<project>/.dango/settings.json` | les réglages propres au projet |
| `<project>/.dango/factory.toml` | la configuration de la Software Factory pour le projet, et ses modèles de prompts dans `.dango/factory/` |
| le dépôt Git du projet | points de contrôle, sous forme de commits sous `refs/ide-checkpoints/` ; un push ou un fetch ordinaire ne les emporte jamais |
| trousseau, service `<id>` | clés d’API de l’agent intégré, des comptes et de la dictée, jetons de CI |
| votre base de données iCloud privée, conteneur `iCloud.app.dango` | ce qu’affiche l’app iPhone et les commandes qu’elle envoie, tant qu’un Mac est connecté ; désactiver la connexion supprime l’entrée de ce Mac |
| `~/.local/bin/dango` | la commande de terminal, si vous l’avez installée |

Claude conserve ses propres sessions sous `~/.claude/projects` ; Dango les lit pour reprendre une session mais ne les modifie pas.

## Limites connues

- **Pas d’App Sandbox** pour l’app elle-même, car terminaux, Git, serveurs de langage et agents en hériteraient ; un dossier doit être de confiance avant que quoi que ce soit qu’il configure ne s’exécute. Antigravity et OpenCode n’ont pas de sandbox que Dango puisse activer.
- **Les espaces de travail distants** ne proposent ni l’agent intégré, ni les worktrees pour les fils, ni l’aperçu en direct des pages statiques.
- **Les outils pour les agents** continuent de fonctionner quand Dango est fermé, y compris dans les espaces de travail distants ; une question à votre intention attend alors dans le fil. Seuls le navigateur, l’affichage de fichiers, les serveurs de langage, les tests et le débogueur ont besoin de l’app ouverte. Les ordres de travail ne reçoivent pas d’outils.
- **La Software Factory** a besoin de bubblewrap (`bwrap`) sur un serveur Linux, et ses worktrees se trouvent dans le dossier de données de l’app.
- **L’app iPhone** n’est pas encore sur l’App Store, a besoin du Mac éveillé avec Dango ouvert, et n’a ni widget ni saisie touche par touche dans un terminal.
- **Les chiffres de consommation et la répartition du contexte de Claude** reposent sur des parties de son protocole marquées comme expérimentales, et sont masqués quand elles manquent.
- **Revenir en arrière dans la conversation** fonctionne pour Claude, Codex et OpenCode ; pour les autres agents, seul le code est restauré.
- **La connexion à la CI via le navigateur** est désactivée ; utilisez `gh`, `glab`, un jeton ou l’environnement.
- **Gemini CLI n’est pas proposé :** Google a mis fin à la connexion avec un compte personnel et renvoie vers Antigravity. Les fils Gemini antérieurs restent lisibles.

## Compiler depuis les sources

Il vous faut :

- macOS 14 ou ultérieur avec les Xcode Command Line Tools (`xcode-select --install`) ; Xcode lui-même n’est nécessaire que pour l’app iPhone et `make icon`.
- Rust tel que le nomme `rust-toolchain.toml`. Le `rust` de Homebrew compile pour le processeur de ce Mac ; la compilation d’une version pour les deux processeurs et l’app iPhone nécessitent rustup, qui installe les cibles que nomme ce fichier.
- Des copies de [splat](https://github.com/sventmueller/splat) et [lowspeak](https://github.com/sventmueller/lowspeak) à côté de celle-ci (`../splat`, `../lowspeak`), chacune sur sa branche `main` ; l’espace de travail en prend des crates par chemin.
- Une copie de [tapa](https://github.com/sventmueller/tapa) à côté de celle-ci (`../tapa`) n’est pas nécessaire ; s’il y en a une, `make check` vérifie aussi que Tapa compile encore avec les crates que les deux apps partagent.
- cmake, pour chaque compilation avec dictée (`make run`, `make build`, `make release`), qui compile whisper.cpp. `make check` compile sans.

| Commande | Ce qu’elle fait |
|---|---|
| `make run` | compile l’app de débogage (`target/debug/Dango Debug.app`) avec iCloud dans l’environnement de développement et l’ouvre ; cela nécessite le certificat Apple Development de l’équipe, utilisez donc `cargo xtask run` pour une app de débogage sans iCloud |
| `cargo xtask companion` | compile l’app iPhone et la démarre dans le simulateur d’iPhone ; `--device` l’installe sur votre iPhone (voir [Installer l’app sur votre iPhone](#installer-lapp-sur-votre-iphone)), `--check` y exécute clippy |
| `make build` | compile l’app de version (`target/release/Dango.app`), signée avec un certificat local que la première compilation crée dans le trousseau de session ; laisse la version dans `Cargo.toml` inchangée |
| `make lint` | mise en forme et clippy ; les avertissements le font échouer |
| `make check` | `lint`, puis les tests des crates modifiées et de celles qui en dépendent (`ALL=1` : tous les tests) ; ne nécessite ni trousseau, ni fenêtre, ni réseau |
| `make test` | `check`, puis l’autotest `probe` et l’audit d’accessibilité, de gauche à droite et de droite à gauche, dans la vraie app |
| `make perf` | les budgets de temps, dans une compilation de version ; n’a de sens que sur un Mac par ailleurs inactif |
| `make release` | une répétition de la publication dans `target/release-dry-run/`, signée avec le certificat local ; n’envoie rien nulle part |
| `make release-notarized` | `check`, puis la version actuelle dans `dist/` : signature Developer ID, notarisation, flux de mises à jour signé avec la clé propre de l’app ; laisse la version dans `Cargo.toml` inchangée |
| `make deploy` | sur un `main` propre, avec ou sans sceau de CI : notarise la prochaine version, la commite dans `Cargo.toml` et les fichiers de verrouillage, téléverse les fichiers de publication, pousse le code et le tag de version, avec le sceau vert de CI s’il existe, puis publie lui-même la version |

Débogage et version sont des apps distinctes avec leurs propres réglages et données. La compilation, les tests, les autotests, la publication et les règles que suit le code sont décrits dans [docs/development.md](../../../docs/development.md), les décisions qui les sous-tendent dans [docs/plan.md](../../../docs/plan.md). Les notes de version sont [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), traduites à côté de chaque README dans `assets/readme/<language>/`.

## Licence

Dango est distribué sous l’une ou l’autre des licences suivantes

- Licence Apache, version 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- Licence MIT ([LICENSE-MIT](../../../LICENSE-MIT))

à votre choix.

Sauf indication contraire explicite de votre part, toute contribution que vous soumettez intentionnellement pour inclusion dans Dango, au sens de la licence Apache-2.0, sera soumise à la double licence ci-dessus, sans conditions supplémentaires.
