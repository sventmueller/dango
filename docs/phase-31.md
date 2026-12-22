# Phase 31 — Weniger Speicher, weniger Last, verlässlichere Sitzungen

- **Ziel:** Ruhende Agenten belegen keinen Speicher, offene Tabs erzeugen keine Dauerlast, und kein Prompt und keine laufende Arbeit geht durch einen Neustart, eine Neuverbindung oder einen hängenden Agenten verloren.
- **Kürzel:** E452–E463 setzen den Plan fort, R164–R167 die Risiken.
- **Herkunft:** Auftrag des Eigentümers vom 2026-12-18 („Alle Empfehlungen umsetzen“) nach der Prüfung durch Codex und Claude (Befunde M…, P… und R… der Sitzung, hier in Klammern). Gemessen an 1.0.48: App 173 MB, Server 45 MB, je Claude-Sitzung mit ihren MCP-Servern 280–300 MB.

## Entscheidungen

### Stufe 1 — Datenverlust und Speicher

- **E452 Der Git-Dateiwächter ist keine Arbeit (M9).** Claude Code hält je Sitzung ein `git … fsmonitor--daemon run` in eigener Prozessgruppe, meist hinter zwei Shells. Genau dieser Prozess und die Hüllen, die nur ihn tragen, verhindern das Parken nicht mehr; jeder andere Prozess zählt weiter als Arbeit, im Zweifel auch ein nicht lesbarer. Die Frist von 3 Minuten bleibt: Claude ist nach 0,3 s wieder bereit, auch mit 17,7 MB Verlauf (gemessen 2026-12-18, Start bis Antwort auf `initialize`).
- **E453 Geparkt bleibt geparkt (M2).** Der Mac übernimmt aus der Sitzungsliste, dass eine Sitzung geparkt ist. Ein Tab außer Sicht meldet sich an ihr erst an, wenn er nach vorn kommt oder einen Prompt erhält; bis dahin zeigt er ihren Verlauf. Das gilt beim Öffnen der App, nach einer Neuverbindung und beim Abgleich der Reiter.
- **E454 Keine Antwort ist nicht Leerlauf (R3, M3; ergänzt E405, E450, E381).** Antworten Agenten oder Factory nicht rechtzeitig, gilt der Server als beschäftigt. Wartende Prompts und laufende Checkpoints zählen als Arbeit. Zwischen der Prüfung „wenn fertig“ und dem Ende nimmt der Server keine neue Arbeit an, und der Linux-Server bietet denselben Vorgang statt Prüfen und Neustarten in zwei Schritten. Das Entfernen eines Arbeitsbereichs wird abgelehnt, wenn unbekannt ist, was darin läuft.
- **E455 Auch der erste Prompt gehört dem Server (R1; ergänzt E445).** Der Prompt eines neuen Threads vom iPhone geht unter der Befehlskennung an die Sitzung und liegt wie jeder andere auf der Platte, bevor die Quittung hinausgeht.
- **E456 Verlorene Anmeldung wird wiederholt (R6; ergänzt E426).** Scheitert die Anmeldung einer einzelnen Sitzung bei stehender Verbindung, versucht der Mac sie mit wachsendem Abstand erneut, ohne dass ein Ereignis nötig ist.
- **E457 Zwischenmeldung behält ihre Art (R7; ergänzt E424).** Die Nachfrage unter einer Kennung wertet auch die Antwort einer Zwischenmeldung aus; eine zugestellte landet nicht wieder im Eingabefeld.

### Stufe 2 — Hängende Agenten und Dauerlast

- **E458 Zweites Stopp beendet den Prozess (R10).** Reagiert ein Agent 10 Sekunden nicht auf Stopp, sagt der Tab das; ein weiteres Stopp beendet dann den Prozess. Die Unterhaltung bleibt und wird mit dem nächsten Prompt fortgesetzt. Nie beendet Dango einen Agenten dabei von selbst. Die Regel liegt im Treiber der Sitzung und gilt für alle Agenten und Clients.
- **E459 Der Server räumt nach einem Absturz auf (R11).** Der Server führt wie die App Buch über seine langlebigen Prozesse und beendet beim nächsten Start, was ein abgestürzter Vorgänger zurückließ.
- **E460 Gleicher Auftrag, keine Abfrage (P1).** Eine Antwort der Factory gilt nur dann als neu, wenn sich der Auftrag geändert hat; der Zeitpunkt des Lesens zählt nicht.
- **E461 Ein Textstück kostet ein Textstück (P2).** Eine Änderung an bestehenden Einträgen baut den Index der Unterhaltung nicht neu auf.

### Stufe 3 — Entfernte Server und iPhone

- **E462 Änderungen in einem Zug und nur das Neue (P3, P4, R12).** Das Lesen einer Sitzung liefert Änderungen, Stand und geänderte Fähigkeiten in einer Antwort, das Anmelden ebenso; wachsender Text geht als Anhang mit Ausgangslänge statt als Ganzes. Ein Eintrag unbekannter Art wird als solcher gezeigt, statt die Sitzung unlesbar zu machen. Ältere Gegenstellen behalten ihren Weg.
- **E463 Jeder Server für sich (P9).** Das iPhone liest seine Server nebeneinander und zeigt jeden, sobald er antwortet.

## Risiken

- **R164 Beendete Hintergrundarbeit.** Eine zu weite Ausnahme in E452 beendete echte Arbeit; sie gilt deshalb nur für genau diesen Befehl, und Tests halten fest, was weiter zählt.
- **R165 Verpasste Änderungen an geparkten Sitzungen.** Das iPhone kann eine Sitzung wecken, an der der Mac nicht angemeldet ist; der Abgleich muss das bemerken (E453).
- **R166 Gemischte Versionen.** Mac, iPhone und Server können verschieden alt sein; E462 braucht eine neue Protokollversion mit Rückfall.
- **R167 Geteilte Crates.** Tapa baut `ide-ui-agent`, `ide-session`, `ide-thread` und `ide-process`; Änderungen bleiben produktneutral.

## Umsetzung

Stand 2026-12-19, alle Stufen im Arbeitsverzeichnis, nicht eingecheckt.

- **E454:** Aufrufe, die Arbeit beginnen, warten an ihrer Verbindung, solange ein Neustart entschieden wird, und laufen weiter, wenn er unterbleibt. Ältere Clients lesen „unbekannt“ als Server, der es nicht sagen kann. Der Linux-Befehl heißt `restart-if-idle` statt `restart --if-idle`, weil ältere Programme ein Zusatzwort übergehen und hart neu starten würden. Nicht gehalten werden Terminaleingaben und Runden, die ein Agent in den Millisekunden zwischen Prüfung und Ende selbst beginnt; das Menü des Servers schließt erst beim Beenden, nicht schon bei der Prüfung. Debug-Builds der App erzwingen den Neustart weiterhin.
- **E455:** Ein Prompt, dessen Agent starb, bevor er sein Protokoll schrieb, erscheint als ungeklärt und wird nie doppelt gesendet.
- **E458:** Den Agenten nimmt der Treiber der Sitzung wieder auf, nicht das Parken, weil das Ende der Sitzung wartende Prompts verwürfe. Bei Codex endet nur die Verbindung dieser Sitzung; die hängende Runde kann im gemeinsamen Codex-Server weiterlaufen. Der Halt eines Auftrags der Factory beendet nie einen Agenten. Nachrichten, die Claude vor dem Stopp in die laufende Runde bekam, gelten als zugestellt.
- **E459:** Der Server führt sein Buch in `server-processes`, getrennt von dem der App, und nur der Inhaber der Socket-Sperre räumt auf. Prozessgruppen unter einem Agenten werden alle 5 Sekunden nachgetragen. Es bleiben Gruppen ohne ihren ersten Prozess, zwischen zwei Blicken umgehängte Prozesse und Dienste, die sich bewusst ablösen. Unter Linux lässt ein Sprung der Uhr um mehr als 2 Sekunden die Prozesse in Ruhe.
- **E460:** Der Auftragsreiter behält seine letzte Ansicht, wenn der Server nicht erreichbar ist; ein Wechsel zwischen zwei Arten von Serverfehler gilt nicht als neu.
- **E462:** Protokoll 5 mit den Befehlen `Read` (mehrere Feeds einer Sitzung, dazu Stand, geändertes Angebot und Einstellungen) und `Open` (Anmelden mit erstem Stand). Aufrufe je Aktualisierung 1 statt 2–4, je Anmeldung 1 statt 5, je Wiederanmeldung 3 statt 6. Am Ende eines wachsenden Textes geht der Eintrag einmal ganz hinüber. Tolerant gelesen werden unbekannte Arten von Einträgen und Hinweisen; ein unbekannter Wert innerhalb eines bekannten Eintrags macht die Sitzung weiterhin unlesbar. Die Fokusansicht blendet unbekannte Einträge aus. Das Register der Factory und Gegenstellen bis Protokoll 4 behalten den alten Weg.

## Nicht in dieser Phase

M1 (MCP-Server ohne `npm exec`) ist eine Frage der MCP-Konfiguration des Nutzers. M4–M8, P5–P8, P10–P12, R2, R4, R5, R8 und R9 bleiben nach der Empfehlung vom 2026-12-18 zurückgestellt: wenig Gewinn oder seltener Auslöser; M5 könnte Terminalverlauf kosten.
