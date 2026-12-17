## Server
- Il server ora conserva i pannelli degli agenti e dei terminali degli spazi di lavoro che esegue. Un pannello aperto sul Mac o su iPhone è lo stesso pannello ovunque, anche per gli spazi di lavoro su server remoti, e un pannello in una cartella di cui non ti fidi ancora appare bloccato finché non la consideri attendibile.
- Il Mac e iPhone restano collegati al server nonostante i cambi di rete, i riavvii e le riconnessioni: un prompt parte una sola volta, nessun aggiornamento va perso e, quando non è chiaro se un messaggio è arrivato, l’app lo dice invece di inviarlo di nuovo.

## iPhone
- iPhone legge i pannelli dal server, così un thread aperto sul Mac compare subito.

## Dietro le quinte
- L’app chiama il sistema tramite interfacce verificate in più punti, e CloudKit e Accessibilità tramite binding revisionati.

## Agenti
- Verificato con Claude Code 2.1.352, Codex 0.179.0 e OpenCode 2.6.3.
