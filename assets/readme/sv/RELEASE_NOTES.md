## Redigerare
- Text som du skriver medan en fil sparas kan inte längre gå förlorad efter en krasch: återställningskopian tas bort först när dokumentet verkligen har sparats, och ett äldre kopieringsjobb kan varken radera en nyare kopia eller ta tillbaka en borttagen.
- Sparandet blir alltid klart: när disken är upptagen eller otillgänglig försöker Dango igen under en begränsad tid utan att frysa, berättar sedan varför och behåller dina osparade ändringar i redigeraren i stället för att hänga sig eller rapportera att det lyckades.
- Att öppna och spara filer går före förhandsvisningar och underhåll i bakgrunden, så en långsam Markdown-förhandsvisning eller en upptagen mapp håller inte längre upp ⌘S; inställningar och fönsterlayouter skrivs inte längre på huvudtråden när disken är upptagen.
- Gå till definition, Sök användningar och symbollistan förbereder sina resultat utanför huvudtråden, slår upp varje rad direkt i stället för att läsa om filen och ignorerar svar som kommer efter att du har skrivit eller bytt flik.
- När du accepterar ett förslag från förutsägelsen ersätts bara den ändrade delen av dokumentet, och kontrollen av hemligheter innan text skickas till en extern leverantör gäller nu exakt den text som skickas, även när en fil öppnas igen med annat innehåll.

## Agenter
- Att bifoga filer till ett meddelande läser dem inte längre på huvudtråden; stora filer och radutdrag läses bara så långt som behövs, och bilagorna behåller sin ordning hur lång tid var och en än tar.
- API-nycklar läses från nyckelringen när de används i stället för att ligga kvar i minnet hela sessionen, raderas sedan ur minnet och hålls utanför diagnostikutdata.
- Dango håller koll på hur mycket minne dess terminaler, redigerare, agenttidslinjer och bilder tar upp och frigör vid minnesbrist data från flikar som inte har synts på ett tag, utan att röra historik, scrollback, markeringar eller osparad text.

## Säkerhet
- Förtroendet för ett projekt följer nu den mapp som en länk pekar på: en länk som flyttas till en annan mapp kontrolleras igen, och en oläsbar förtroendefil blockerar ändringar i stället för att skrivas över.

## Dango Server
- Förfrågningar till agenter får alltid ett svar: en misslyckad start, en krasch i en förfrågan eller en förlorad anslutning avslutar de väntande förfrågningarna med ett tydligt skäl, en ny process tar över och inget kommando körs två gånger; kön är begränsad i storlek och har alltid plats för att stoppa en session.

## iPhone
- En tråd räknas som aktiv medan dess bakgrundsagenter körs, även efter att dess eget svar har tagit slut.
- CI-körningar och jobb som hoppades över, avbröts eller slutade utan resultat visas som sådana i grått i stället för som lyckade, och ett överhoppat jobb säger att det saknar logg i stället för att påstå att repot inte finns.
- Utkast i Software Factory kan visas, redigeras, startas och slängas på iPhonen; en öppen utkastflik tar in ändringarna från iPhonen, och iPhonen ansluter till en omstartad server i stället för den inaktuella.
