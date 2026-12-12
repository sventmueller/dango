## Dango Server
- Terminal, sesi agen, Software Factory, dan koneksi iPhone kini berjalan di Dango Server, aplikasi latar belakang dengan ikonnya sendiri di bar menu. Menutup Dango tidak lagi menghentikannya: buka Dango lagi dan terminal serta thread yang sama terus berjalan. Anda keluar dari server melalui ikonnya di bar menu, dan server bertanya dulu selama agen, terminal dengan agen, atau order kerja sedang berjalan.
- Halaman pengaturan baru “Server” menampilkan sejak kapan server berjalan, versinya, serta Mac dan iPhone yang terhubung, dan menawarkan mulai saat masuk, mulai ulang, keluar, dan log.
- Perangkat lain terhubung langsung melalui jaringan, misalnya lewat Tailscale atau terowongan ssh, setelah Anda memasangkannya sekali dengan kode enam digit; setiap koneksi dienkripsi, dan setiap perangkat yang dipasangkan dapat dihapus.
- Program terminal kini berjalan di bawah “Dango Server”, sehingga macOS meminta sekali lagi izin yang telah Anda berikan kepada Dango.

## Ruang Kerja Jarak Jauh
- Di host yang memasang server Dango, terminal dan agen berjalan di host itu sendiri: keduanya terus berjalan saat koneksi terputus dan ada lagi saat Anda terhubung kembali. Dango terhubung langsung melalui jaringan bila bisa, dan jika tidak, melalui ssh.
- Server Linux muncul di iPhone melalui iCloud bahkan saat Mac Anda mati; Mac memasangkannya sendiri saat berikutnya terhubung.
- Di host Linux tanpa server, Dango menawarkan untuk memasangnya dengan sekali klik: Dango membawa server untuk x86_64 dan arm64, menjalankannya dengan systemd saat masuk, dan menjaganya pada versi Dango. “Server Dango…” di menu ruang kerja memasang atau menghapusnya.

## iPhone
- Agen dan terminal tetap terlihat dan dapat dijawab selama Dango ditutup di Mac, dan “Thread AI Baru” memulai sesi di server.
- Server langsung kini diatur di pengaturan aplikasi, bukan lewat tombol tersendiri di daftar.

## Mac
- Jendela pengaturan membesar dan mengecil mengikuti ukuran teks antarmuka, dan barisnya kini bernama “Antarmuka”.
- Pembaruan hanya mengunduh apa yang berubah sejak salah satu dari tiga versi terakhir, dan image disk lebih kecil.
- Berpindah ruang kerja dalam layar penuh tidak lagi membuat jendela membeku di balik gambar diam.
- Item akun di bar alat menampilkan sosok orang, bukan pengukur lima jam.
- Folder log menyimpan setiap laporan diagnostik di app.log.
