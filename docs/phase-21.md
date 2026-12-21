# Dango — Phase 21: iCloud-Verkehr unabhängig von der Zahl der Projekte

**Auftrag des Eigentümers am 2026-12-11, ganze Phase am selben Tag freigegeben; abgeglichen mit unabhängigen Entwürfen von Codex und Fable.** Anlass: Ein Nutzer mit sehr vielen Projekten und vielen gleichzeitig laufenden Agents wünscht sich in der iPhone-App einen Knopf zum Neuladen, weil Änderungen spät oder gar nicht ankommen. Grundlage sind E240 (iCloud als einziger Weg), E241, E253, E260, E261, E269, E271 und E272.

- **Kürzel:** V1–V9 sind die Nummern des Vorschlags, unter denen der Eigentümer entschieden hat; sie gelten als E273–E281 (V1 = E273 … V9 = E281). R113–R117 sind die Risiken.
- **Entscheidungen des Eigentümers (2026-12-11):** alle sechs Stufen; Mitteilungen ab 6 pro Minute und Mac gesammelt (E275).
- **Unverändert:** iCloud bleibt der einzige Weg, kein eigener Server (E240); Inhalte bleiben verschlüsselt (E272); die gemeinsamen Crates `ide-cloud`, `ide-companion` und `ide-ui-companion` bleiben ohne Produktnamen, und Tapa muss nach jeder Stufe bauen (E204, E266).

## Befund

Der Verkehr wächst heute mit der Zahl der laufenden Agents, nicht mit dem, was jemand auf dem iPhone ansieht. Ab einer gewissen Menge drosselt iCloud den Mac, und dann hängt alles, nicht nur die Threads.

- **B1 Jeder Agent schreibt, auch ohne iPhone.** Für jeden Agent-Tab schreibt der Mac Thread- und Tail-Datensatz, ob eine iPhone-App offen ist oder nicht (`ide-ui-companion/src/threads.rs:80`). Ein streamender Agent schreibt bis zu einmal pro Sekunde, Werkzeugaufrufe und Statuswechsel bis zu fünfmal (`SETTLE` 200 ms). Jede Sitzung ist eine eigene Anfrage (`threads.rs:294`), der Tail wächst bis 32 KB, am Ende des Streams kommt der ganze Thread bis 200 KB dazu (`threads/build.rs:105-141`). Jeder Durchlauf baut die Ansicht dazu auf einem Worker neu: CPU ohne Nutzen, wenn niemand hinsieht. Bei 20 streamenden Agents sind das 20 bis 100 Schreibanfragen pro Sekunde.
- **B2 Eine Drosselung hält alles an.** Jede App hat ein einziges Wartetor für alle Anfragen (`ide-cloud/src/cloud.rs`, `gate.rs`). Verlangt iCloud nach zu vielen Thread-Schreibvorgängen eine Pause, warten auch der Snapshot, Quittungen und Antworten auf Befehle, Terminalzeilen und Mitteilungen. Nach der Pause gehen alle gehaltenen Anfragen auf einmal hinaus (`release`), was die nächste Drosselung auslöst. Für den Nutzer sieht das aus wie „es kommt nichts mehr“.
- **B3 Mitteilungen hängen am Thread-Pfad.** Ob ein Agent wartet, ergibt sich erst beim Bau des Threads (`threads/build.rs:112`). Ein gehaltener Thread-Schreibvorgang verzögert darum auch die Mitteilung. Schlägt das Speichern einer Mitteilung fehl, gilt sie trotzdem als verschickt und wird nie wiederholt (`threads.rs:348`, die Kennung steht vor dem Speichern in der Liste): Die Mitteilung geht verloren.
- **B4 Jeder Thread-Schreibvorgang ist ein Push.** Das iPhone hat ein stilles Abo auf alle Thread-Datensätze (`ide-companion-ios/src/link.rs:67`). Tail und ganzer Thread sind derselbe Typ, also zwei Pushes. iOS drosselt stille Pushes und fasst sie zusammen. Die App wird auch für Threads geweckt, die gar nicht auf dem Bildschirm sind.
- **B5 Feste Abfragen des Macs.** Solange ein iPhone vorne ist, liest der Mac die Anwesenheit viermal pro Sekunde, fragt die Befehle jede Sekunde ab und schreibt alle 10 s ein Lebenszeichen (`commands.rs:71-79`). Sonst liest er die Anwesenheit alle 2 s. Das ist unabhängig von der Zahl der Agents, verbraucht aber dasselbe Kontingent.
- **B6 Der Snapshot wächst mit.** Der Datensatz eines Macs trägt alle Arbeitsbereiche und Sitzungen und wird nach jeder Änderung binnen einer Sekunde neu geschrieben. Jeder Schreibvorgang ist ein Push und ein Neuladen auf dem iPhone. Bei sehr vielen Projekten nähert er sich der Grenze von 1 MB pro Datensatz. Gemessen ist das noch nicht.
- **B7 Neu laden gibt es schon.** Herunterziehen lädt Liste und Thread neu (`workspaces.rs:74`, `thread.rs:113`), der offene Thread liest ohnehin jede Sekunde nach. Ein eigener Knopf hilft nicht, solange die Daten wegen B2 gar nicht in iCloud liegen. Was fehlt, ist eine Anzeige, wie alt das Gezeigte ist.

## Grundsatz

Verkehr folgt dem, was ein iPhone gerade zeigt, nicht dem, was auf dem Mac passiert. Ohne Betrachter schreibt der Mac nur Snapshot und Mitteilungen. Mit Betrachter schreibt er nur die Threads, die offen sind, gesammelt in einer Anfrage pro Runde. Steuerung (Befehle, Quittungen, Mitteilungen) hat Vorrang und wird von Massendaten nie blockiert.

## Vorschlag

- **E273 (V1) Messen:** `ide-cloud` zählt je Priorität Anfragen, Datensätze, Bytes, Wartezeit in der Warteschlange und Drosselungen (`Cloud::stats`). Die Sammlung der Thread-Datensätze ist ein reiner Baustein ohne iCloud (`threads/batch.rs`); ein Lasttest darin lässt 10, 100 und 500 Agents eine Minute lang jede Sekunde schreiben und prüft die Zahl der Anfragen und Bytes ohne iPhone, mit zwei betrachteten Threads und mit einem iPhone älterer Version. Ein Selbsttest mit echten Agent-Tabs entfällt, weil Selbsttests iCloud nicht erreichen und die Zähler dort leer blieben.
- **E274 (V2) Lanes mit Kontingent in `ide-cloud`:** Vier Lanes in fester Reihenfolge: Steuerung (Befehle lesen, Quittungen, Antworten, Mitteilungen, Lebenszeichen), Stand (Snapshot), Betrachtet (offene Threads, Terminalzeilen), Masse (ganze Threads nachholen, Aufräumen). Jede Lane hat ein Token-Bucket, Steuerung eine feste Reserve. Höchstens zwei Anfragen sind gleichzeitig unterwegs, eine davon für Steuerung reserviert. Ein noch nicht gesendeter Datensatz wird durch einen neueren gleichen Namens ersetzt statt hinten angestellt. Nach einer Drosselung warten alle Lanes die verlangte Zeit, gehen dann aber gestaffelt in Prioritätsreihenfolge hinaus, nicht auf einmal; Masse wartet exponentiell länger. Die Lanes sind produktneutral, welche Anfrage in welche Lane gehört, entscheiden die Companion-Crates.
- **E275 (V3) Mitteilungen getrennt vom Thread-Bau:** Ob ein Agent wartet, ermittelt der Mac direkt aus den offenen Anfragen des Threads, ohne den Thread zu bauen, und speichert die Mitteilung über die Lane Steuerung. Als verschickt gilt sie erst nach erfolgreichem Speichern, sonst wird sie mit derselben Kennung wiederholt (behebt B3). Bis zu 6 Mitteilungen pro Minute und Mac gehen einzeln, Anfragen mit „Erlauben“ und „Ablehnen“; darüber schreibt der Mac höchstens einmal pro Minute eine Sammelmitteilung („Weitere Anfragen warten auf dich: 5“, Datensatz `many-<Mac>-…`), deren Tipp die Übersicht öffnet, und nimmt sie zurück, sobald keine zurückgehaltene Anfrage mehr wartet (Entscheidung des Eigentümers). Hinweise auf fertige Agents, wartende Aufträge und fehlgeschlagene Pipelines zählen mit; über der Grenze entfallen sie, die Übersicht zeigt sie weiter. Mit der Mitteilung geht der ganze Thread im selben Auftrag mit, damit ein Tipp darauf den aktuellen Stand öffnet.
- **E276 (V4) Ohne Betrachter keine Threads:** Einen Thread, den gerade kein iPhone ansieht, baut und schreibt der Mac nicht; er bleibt als geändert vorgemerkt und wird gebaut, sobald ihn ein iPhone ansieht (E277). Ausnahme ist ein Thread, dessen Agent auf den Nutzer wartet oder dessen Mitteilung noch zurückgenommen werden muss: Er wird gebaut und mit der Mitteilung als Ganzes geschrieben (E275). Ohne iPhone bleiben so Snapshot und Mitteilungen.
- **E277 (V5) Betrachten auf Abruf:** Das iPhone sagt, welche Threads es zeigt: Es schickt `Watch { sessions }` mit höchstens 2 Sitzungen beim Öffnen und Schließen eines Threads, beim Wechsel nach vorne und dann alle 10 s, solange es vorne ist; der Mac hält eine Betrachtung 20 s, gezählt nach seiner eigenen Uhr ab dem Lesen, damit eine nachgehende Uhr des iPhones eine Betrachtung nicht vorzeitig beendet; der Push zum Anwesenheitsdatensatz lässt ihn sofort lesen, statt bis zur nächsten Runde zu warten. `Watch` steht nur im Anwesenheitsdatensatz des iPhones, wird nie als eigener Befehl gespeichert und nie beantwortet, und das iPhone schickt es nur, wenn alle aktiven Macs es im Snapshot ankündigen (`watch`), weil ältere Macs die Befehlsliste des Anwesenheitsdatensatzes sonst ganz verwerfen. Der Mac schreibt nur betrachtete Sitzungen, höchstens einmal pro Sekunde, und eine, die gerade betrachtet zu werden beginnt, einmal als Ganzes, weil ihre Datensätze inzwischen aufgeräumt sein können. Die Datensätze bleiben `tail-` und `thread-` vom Typ `Thread`: Abweichend vom Vorschlag gibt es keinen eigenen `watch-`-Datensatz, denn ohne Push-Abo auf Threads (E279) lösen sie keine Pushes mehr aus, und das iPhone liest sie unverändert.
- **E278 (V6) Eine Anfrage pro Runde:** Die fälligen Thread-Datensätze aller Sitzungen gehen gesammelt hinaus, eine Anfrage zur Zeit und höchstens alle 0,5 s, betrachtete und wartende Threads zuerst und mit Priorität „Betrachtet“, die übrigen mit „Masse“. Eine Anfrage nimmt bis 400 Datensätze und 1,5 MB, die Datensätze einer Sitzung immer zusammen; was nicht passt, geht mit der nächsten.
- **E279 (V7) Keine Pushes für Thread-Inhalte:** Das iPhone löscht sein Abo auf Threads, denn der offene Thread liest ohnehin jede Sekunde nach. Pushes bleiben für den Snapshot (Liste der Arbeitsbereiche) und die Mitteilungen.
- **E280 (V8) Snapshot und Abfragen gezügelt:** Der Snapshot sammelt Änderungen eine Sekunde, solange ein iPhone in den letzten 2 Minuten vorne war, sonst 10 s; kommt ein iPhone nach vorne, geht der gesammelte Stand sofort hinaus. Der Mac liest die Anwesenheit im Vordergrund zweimal pro Sekunde statt viermal, im Leerlauf alle 5 s statt alle 2 s und gar nicht mehr zwischen den Abfragen alle 30 s, wenn das letzte iPhone vor über einem Tag vorne war. Ein Aufteilen des Snapshots folgt nur, wenn die Zähler (E273) zeigen, dass seine Größe zählt.
- **E281 (V9) Stand sichtbar statt Neuladen-Knopf:** Liste und Thread zeigen dezent, wie lange das letzte erfolgreiche Lesen aus iCloud her ist („Stand vor 12 s · Zum Aktualisieren nach unten ziehen“), sobald es älter als 5 s ist. Das beantwortet den Wunsch nach dem Knopf: Der Nutzer sieht, ob das iPhone nichts mehr holt, und lernt das Herunterziehen; ob der Mac nicht liefert, zeigt schon die Erreichbarkeit (E261).

## Grenzwerte

Ziele pro Mac-Instanz, unabhängig von der Zahl der Projekte und Agents. Die Werte sind Vorschläge; V1 misst die Ausgangslage und belegt sie.

| Zustand | Schreiben | Lesen | Daten hoch | Pushes ans iPhone |
|---|---|---|---|---|
| Kein iPhone vorne | ≤ 0,2 Anfragen/s im Mittel | ≤ 0,25 Anfragen/s | nahe 0 | ≤ 6/min, Snapshot und Mitteilungen |
| iPhone vorne | ≤ 2 Anfragen/s | ≤ 3 Anfragen/s | ≤ 64 KB/s, Spitze 400 KB | ≤ 60/min, nur Snapshot, keine aus Threads |

Dazu: höchstens 1 s vom Warten eines Agents bis zum Absenden der Mitteilung, auch mit 200 streamenden Agents; im betrachteten Thread höchstens 3 s vom Text auf dem Mac bis zur Anzeige (95. Perzentil, auf dem Gerät gemessen).

## Übergang und Risiken

- **R113 Neuer Mac, altes iPhone:** Ein altes iPhone schickt nie `Watch`. Ein Anwesenheitsdatensatz, der nie ein `Watch` trug, gilt als altes iPhone: Solange es vorne ist, schreibt der Mac alle Threads wie bisher, aber gesammelt (E278) und mit niedrigster Priorität.
- **R114 Alter Mac, neues iPhone:** Kündigt ein aktiver Mac `watch` nicht an, schickt das iPhone kein `Watch`; die neuen Macs behandeln es dann wie ein altes iPhone (R113). Ein alter Mac schreibt weiter alle Threads wie bisher.
- **R115 Abo auf Threads:** Das neue iPhone löscht das Abo, ein altes legt es beim Start wieder an. Das schadet nicht mehr, sobald der Mac Threads selten schreibt.
- **R116 Erstes Öffnen:** Ein Thread, den vorher niemand ansah, braucht etwa 1–2 s (Anwesenheit lesen, bauen, speichern, lesen), bis er aktuell ist. Das iPhone zeigt solange, was es von ihm hat.
- **R117 Ruhezustand des Macs:** Ein betrachteter Thread muss App Nap verhindern, wie es heute die Anwesenheit eines iPhones tut.
- Ob iCloud pro Gerät, pro Datenbank oder pro Zone drosselt und wo die Grenzen genau liegen, dokumentiert Apple nicht. Die Lanes sind darum so ausgelegt, dass sie die Grenze gar nicht erst erreichen, statt sie auszureizen.

## Reihenfolge

Jede Stufe ist für sich auslieferbar und senkt den Verkehr ohne die nächste.

1. **Messen (V1):** Zähler und Lasttest; ergibt die Ausgangswerte.
2. **Vorrang und Mitteilungen (V2, V3):** Lanes mit Kontingent und gestaffelter Freigabe; Mitteilungen ohne Thread-Bau und mit Wiederholung. Behebt B2 und B3 ohne Protokolländerung, also auch für Stefans heutige iPhone-App.
3. **Ohne Betrachter nichts (V4) und eine Anfrage pro Runde (V6):** Beseitigt den größten Teil von B1, ebenfalls ohne Protokolländerung.
4. **Betrachten auf Abruf (V5) mit Ankündigungen (R113, R114):** braucht Mac und iPhone neu.
5. **Pushes für Threads weg (V7):** sobald alle Geräte Stufe 4 haben.
6. **Snapshot und Abfragen gezügelt (V8), Stand sichtbar (V9):** V9 kann jederzeit vorgezogen werden.

## Abgleich der Entwürfe

Codex und Fable kamen unabhängig auf dieselben Ursachen (B1, B2, B4) und auf denselben Kern: schreiben nach Betrachter, sammeln, Vorrang für Steuerung. Fable fand B3 (Mitteilungen warten auf den Thread-Bau) und B5, Codex den Verlust einer Mitteilung nach einem Fehlschlag; beides ist im Code bestätigt. Unterschiede und wie sie hier entschieden sind:

- **Wie das iPhone sagt, was es ansieht:** Codex schlug vier feste Plätze pro Mac vor, mit Vergleichen-und-Speichern und Leasing. Fable schlug den Befehl `Watch` über den bestehenden Befehlsweg vor. Übernommen ist `Watch`: kein neuer Datensatztyp, verschlüsselt, keine Wettläufe zwischen mehreren iPhones, und es folgt dem bewährten Muster der Terminals (E269).
- **Snapshot:** Codex wollte ihn sofort in Seiten aufteilen, Fable erst nach Messung. Übernommen ist die Messung zuerst (V1, V8): Das Aufteilen kostet eine Schemaänderung und eine Abfrage mehr pro Öffnen.
- **Mitteilungen bei vielen wartenden Agents:** Codex wies darauf hin, dass unbegrenzt viele sofortige Mitteilungen und eine feste Obergrenze sich ausschließen. Offen ist darum eine Entscheidung des Eigentümers (siehe unten).
- **Neu laden:** Codex schlug einen Knopf mit Zeitstempel vor, Fable verwies auf das vorhandene Herunterziehen. Übernommen ist die Altersanzeige ohne Knopf (V9).
