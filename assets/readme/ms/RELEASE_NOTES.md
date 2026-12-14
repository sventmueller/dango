## Editor
- Prettier hanya mengubah teks anda apabila ia telah membaca seluruh fail dan menjawab dengan lengkap; jika tidak, teks kekal seperti asal dan Dango memberitahu anda sebabnya. Pemformatan dikira di latar belakang dan digunakan sebagai satu langkah buat asal, dan apa-apa yang anda taip sementara itu tidak akan sekali-kali ditulis ganti.
- Memformat fail besar dan membuat asal penamaan semula merentas fail kini menggunakan jauh kurang memori: memformat fail 6 MB memerlukan kira-kira satu pertiga kurang pada puncaknya.
- Diagnostik, warna semantik dan rangka mengikuti penaipan di permulaan fail besar tanpa mengalihkan setiap tanda satu demi satu.
- Ganti dalam Projek dan perubahan pelayan bahasa merentas fail mencari failnya di luar thread utama dan, sebelum digunakan, menyemak semula bahawa setiap fail tidak berubah dan foldernya masih dipercayai, jadi anda boleh terus menaip dan perubahan yang belum disimpan dikekalkan.

## Ejen dan terminal
- Semasa ejen menstrim, terminal mencetak output dan diagnostik tiba, taipan dan klik anda didahulukan; kemas kini di latar belakang menunggu paling lama beberapa bingkai dan terus bergerak.
- Editor, tab AI dan terminal yang ditutup membebaskan memorinya serta-merta, dan garis masa ejen serta mod salin terminal tidak lagi menyimpan salinan kedua bagi apa yang dipaparkan.

## Docker, Git dan Prettier
- Output yang terpotong atau melebihi hadnya dikira sebagai ralat dan bukan kejayaan separa, dan program yang membiarkan outputnya terbuka dihentikan apabila tempohnya tamat.

## Seting
- Seting yang diubah berkuat kuasa sebaik sahaja disimpan; jika penyimpanan gagal, nilai sebelumnya kekal di mana-mana.

## Dango Server
- Mesej antara Dango dan pelayan serta output terminal dihadkan mengikut saiz dan bukan hanya bilangan, supaya sambungan yang perlahan tidak dapat memenuhkan memori, dan menghentikan sesi sentiasa sampai.
- Bagi setiap jenis permintaan, telah ditetapkan secara jelas sama ada ia boleh datang melalui rangkaian.

## iPhone
- Permintaan keizinan daripada sesi Claude boleh dijawab dari iPhone dengan setiap pilihan yang ditawarkan oleh kad, seperti membenarkan arahan untuk seluruh sesi, termasuk sebelum ejen menamakan sesinya.
