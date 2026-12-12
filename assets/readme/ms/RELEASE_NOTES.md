## Pelayan Linux
- Pelayan Linux kini menawarkan iPhone segala yang ditawarkan Mac, juga semasa Mac anda dimatikan: status Git, diff, commit dan push, menyemak imbas, pratonton, mencipta dan menyimpan fail, larian CI dengan log masing-masing, mula semula dan pembaikan, setiap ejen yang dipasang pada hos dan bukannya tiga ejen tetap, serta Software Factory.
- iPhone memberitahu anda apabila ejen pada pelayan Linux selesai, pesanan kerja menunggu anda atau pipeline gagal, dan meminta keizinan ejen daripada anda di sana.
- Git, CI dan Software Factory pada pelayan Linux menggunakan bukti kelayakan hos itu sendiri (gh, glab atau pemboleh ubah persekitaran); tiada apa-apa diambil daripada Mac anda.
- Software Factory pada pelayan Linux menjalankan pemeriksaannya dan arahan ejen dalam sandbox bubblewrap. Tanpa bubblewrap yang berfungsi, ia kekal dimatikan dan iPhone menyatakan sebabnya.
- Pada Linux 6.12 dan lebih baharu, sandbox juga menyekat sambungan ke soket abstrak dan isyarat kepada proses di luarnya, serta menyembunyikan fail bukti kelayakan yang hanya dicipta selepas permulaan.

## iPhone
- Ruang kerja pelayan Linux tidak lagi muncul dua kali semasa Mac anda membukanya.
