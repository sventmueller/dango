## Dango Server
- Terminalele, sesiunile agenților, Software Factory și legătura cu iPhone rulează acum în Dango Server, o aplicație de fundal cu propria pictogramă în bara de meniu. Închiderea Dango nu le mai oprește: deschideți din nou Dango și aceleași terminale și conversații continuă. Serverul îl închideți din pictograma sa din bara de meniu, iar acesta întreabă mai întâi cât timp rulează agenți, terminale cu agenți sau ordine de lucru.
- Noua pagină de configurări „Server” arată de când rulează serverul, versiunea sa și dispozitivele Mac și iPhone conectate și oferă pornirea la autentificare, repornirea, închiderea și jurnalul.
- Alte dispozitive se conectează direct prin rețea, de exemplu prin Tailscale sau printr-un tunel ssh, după ce le-ați asociat o dată cu un cod de șase cifre; fiecare conexiune este criptată, iar fiecare dispozitiv asociat poate fi eliminat.
- Programele din terminal rulează acum sub „Dango Server”, așa că macOS cere din nou permisiunile pe care le-ați acordat aplicației Dango.

## Spații de lucru la distanță
- Pe o gazdă cu serverul Dango instalat, terminalele și agenții rulează pe gazda însăși: continuă când conexiunea se întrerupe și sunt din nou acolo când vă reconectați. Dango se conectează direct prin rețea când poate, iar altfel prin ssh.
- Un server Linux apare pe iPhone prin iCloud chiar și când Mac-ul dumneavoastră este oprit; Mac-ul îl asociază singur data viitoare când se conectează.
- Pe o gazdă Linux fără server, Dango oferă să îl instaleze cu un clic: aduce serverul pentru x86_64 și arm64, îl pornește cu systemd la autentificare și îl menține la versiunea Dango. „Serverul Dango…” din meniul spațiului de lucru îl instalează sau îl elimină.

## iPhone
- Agenții și terminalele rămân vizibili și li se poate răspunde cât timp Dango este închis pe Mac, iar „Conversație IA nouă” pornește sesiunea pe server.
- Serverele directe se configurează acum în configurările aplicației, în loc de un buton separat în listă.

## Mac
- Fereastra de configurări crește și se micșorează odată cu dimensiunea textului interfeței, iar rândul ei se numește acum „Interfață”.
- Actualizările descarcă doar ce s-a schimbat de la una dintre ultimele trei versiuni, iar imaginea de disc este mai mică.
- Comutarea spațiilor de lucru pe tot ecranul nu mai lasă fereastra înghețată în spatele unei imagini statice.
- Elementul conturilor din bara de instrumente arată o persoană în locul indicatorului de cinci ore.
- Dosarul de jurnale păstrează fiecare raport de diagnosticare în app.log.
