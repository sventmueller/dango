## Terminal
- Bir terminal geçmişinde geriye kaydırılmışken pencereyi yeniden boyutlandırmak artık Dango’nun çökmesine yol açmıyor.
- Panoya 64 KB’tan fazla veri gönderen bir program artık orada kesilmiş bir parça bırakmıyor; Dango isteğin tamamını yok sayıyor.
- Bir terminalin kaydırma veya yeniden boyutlandırmadan sonra kısa bir süre daha eski bir ekran gösterdiği nadir bir durum düzeltildi.

## AI sekmesi
- Codex’e veya Codex üzerinden bir MCP sunucusuna oturum açmak artık başarılı olup olmadığını bildiriyor ve açık bir iletişim kutusu yeni durumu gösteriyor.

## Git
- Dango bir deponun `.git` dosyasını tam olarak Git gibi okuyor; en fazla 1 MiB ve asla bir bağlantı üzerinden değil. Böylece hazırlanmış bir depo artık Dango’ya gigabaytlarca veri ya da bağlantının gösterdiği dosyayı okutamıyor.
