## Redigerare
- Prettier ändrar bara din text när det har läst hela filen och svarat fullständigt; annars förblir texten som den var och Dango berättar varför. Formateringen beräknas i bakgrunden och tillämpas som ett enda ångra-steg, och det du skriver under tiden skrivs aldrig över.
- Att formatera en stor fil och ångra ett namnbyte över flera filer tar mycket mindre minne: att formatera en fil på 6 MB kräver ungefär en tredjedel mindre när det är som mest.
- Diagnostik, semantiska färger och dispositionen hänger med i skrivandet i början av en stor fil, utan att flytta varje markering en i taget.
- Ersätt i projekt och språkservrars ändringar över flera filer slår upp sina filer utanför huvudtråden och kontrollerar igen innan de tillämpas att varje fil är oförändrad och dess mapp fortfarande betrodd, så att du kan fortsätta skriva och osparade ändringar behålls.

## Agenter och terminaler
- Medan en agent strömmar, en terminal skriver ut och diagnostik kommer in går dina tangenttryckningar och klick först; uppdateringarna i bakgrunden väntar högst några bildrutor och fortsätter framåt.
- Stängda redigerare, AI-flikar och terminaler frigör sitt minne direkt, och agenternas tidslinjer och terminalens kopieringsläge behåller inte längre en andra kopia av det de visar.

## Docker, Git och Prettier
- Utdata som har kapats eller är större än sin gräns räknas som ett fel i stället för en delvis framgång, och ett program som håller sina utdata öppna stoppas vid sin tidsgräns.

## Inställningar
- En ändrad inställning gäller så snart den har sparats; om sparandet misslyckas finns det tidigare värdet kvar överallt.

## Dango Server
- Meddelanden mellan Dango och servern samt terminalutdata begränsas efter storlek och inte bara efter antal, så att en långsam anslutning inte kan fylla minnet, och att stoppa en session går alltid igenom.
- För varje slags förfrågan är det uttryckligen bestämt om den får komma över nätverket.

## iPhone
- Behörighetsförfrågningar från Claude-sessioner kan besvaras på iPhone med alla alternativ som kortet erbjuder, till exempel att tillåta ett kommando för hela sessionen, även innan agenten har namngett sin session.
