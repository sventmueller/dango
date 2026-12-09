## Claude-konton
- En ny meny ”Claude-konto” i verktygsfältet växlar mellan din egen Claude-inloggning, fler Claude-abonnemang och API-nycklar från Claude Console. Nya sessioner och arbetsordrar körs med det valda kontot, medan pågående behåller sitt; så kan ett abonnemang och en API-nyckel arbeta sida vid sida, och en konversation fortsätter under ett annat konto när en gräns har nåtts.
- Ett ytterligare abonnemang loggar in i en terminal med `claude auth login`, och Dango ser aldrig inloggningen; det delar inställningar, skills, insticksprogram, CLAUDE.md och historiken med ditt eget konto. API-nycklar stannar i den här Macens nyckelring och går bara till Claude.
- Menyn visar femtimmars- och veckogränsen för varje abonnemang, avlästa utan att något av dem förbrukas, och symbolen i verktygsfältet visar det aktiva kontots femtimmarsgräns som en mätare.

## Arbetsytor
- Att växla arbetsyta i ett fönster går många gånger snabbare: En arbetsyta håller ihop sina flikar medan den inte syns och kommer tillbaka direkt i stället för att byggas upp igen flik för flik.
