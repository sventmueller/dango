## Dango Server
- Terminal, sesi ejen, Software Factory dan sambungan iPhone kini berjalan dalam Dango Server, apl latar belakang dengan ikonnya sendiri dalam bar menu. Menutup Dango tidak lagi menamatkannya: buka Dango semula dan terminal serta thread yang sama terus berjalan. Anda keluar daripada pelayan melalui ikonnya dalam bar menu, dan ia bertanya dahulu selagi ejen, terminal dengan ejen atau pesanan kerja sedang berjalan.
- Halaman tetapan baharu “Pelayan” menunjukkan sejak bila pelayan berjalan, versinya serta Mac dan iPhone yang disambungkan, dan menawarkan mula semasa log masuk, mula semula, keluar dan log.
- Peranti lain bersambung terus melalui rangkaian, contohnya melalui Tailscale atau terowong ssh, selepas anda memasangkannya sekali dengan kod enam digit; setiap sambungan disulitkan, dan setiap peranti yang dipasangkan boleh dialih keluar.
- Program terminal kini berjalan di bawah “Dango Server”, jadi macOS meminta sekali lagi kebenaran yang telah anda berikan kepada Dango.

## Ruang Kerja Jauh
- Pada hos yang dipasang dengan pelayan Dango, terminal dan ejen berjalan pada hos itu sendiri: ia terus berjalan apabila sambungan terputus dan ada semula apabila anda bersambung semula. Dango bersambung terus melalui rangkaian apabila boleh, dan jika tidak, melalui ssh.
- Pelayan Linux muncul pada iPhone melalui iCloud walaupun semasa Mac anda dimatikan; Mac memasangkannya sendiri pada kali seterusnya ia bersambung.
- Pada hos Linux tanpa pelayan, Dango menawarkan untuk memasangnya dengan satu klik: ia membawa pelayan untuk x86_64 dan arm64, memulakannya dengan systemd semasa log masuk dan mengekalkannya pada versi Dango. “Pelayan Dango…” dalam menu ruang kerja memasang atau mengalih keluarnya.

## iPhone
- Ejen dan terminal kekal kelihatan dan boleh dijawab semasa Dango ditutup pada Mac, dan “Thread AI Baharu” memulakan sesi pada pelayan.
- Pelayan langsung kini disediakan dalam tetapan apl dan bukan melalui butang berasingan dalam senarai.

## Mac
- Tetingkap tetapan membesar dan mengecil mengikut saiz teks antara muka, dan barisnya kini dinamakan “Antara muka”.
- Kemas kini hanya memuat turun apa yang berubah sejak salah satu daripada tiga versi terakhir, dan imej cakera lebih kecil.
- Menukar ruang kerja dalam skrin penuh tidak lagi membiarkan tetingkap beku di sebalik gambar pegun.
- Item akaun dalam bar alat menunjukkan orang dan bukannya tolok lima jam.
- Folder log menyimpan setiap laporan diagnostik dalam app.log.
