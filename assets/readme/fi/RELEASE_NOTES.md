## Pääte
- Ohjelmat voivat näyttää kuvia: kittyn grafiikkaprotokolla animaatioineen ja Unicode-paikkamerkkeineen, Sixel sekä iTerm2:n upotetut kuvat. Työkalut kuten `kitten icat`, `timg`, `chafa` ja `img2sixel` toimivat ilman asetuksia. Kuvatiedostot puretaan eristetyssä purkajassa.
- Ohjelmat voivat rekisteröidä omia kuvakkeitaan Glyph Protocolilla ja sijoittaa 3D-malleja (OBJ, STL, glTF) päätteeseen Ratty Graphics Protocolilla.
- Ilmoitukset, joita ohjelmat lähettävät OSC 99:llä kuten `kitten notify`, voivat sisältää painikkeita ja saapua hiljaa. Napsautus, valittu painike ja sulkeminen välitetään takaisin ohjelmalle, joten `kitten notify -w` päättyy.
- Monivärinen tuloste on paljon nopeampi, pitkä historia säilyttää kaikki värinsä, piirtäminen tekee vähemmän toistuvaa työtä ja kirjoittaminen asetetaan etusijalle runsaan tulosteen aikana.

## AI-välilehti
- Agentin asentaminen ACP-rekisteristä ei enää hidasta AI-välilehteä latauksen aikana: edistyminen päivittyy nyt viisi kertaa sekunnissa jokaisen luetun palan sijaan.
