# İnceleme çizelgesi, 2026-12-16: "Review" aşamasındaki 41 kart

Hazırlayan: agent-249 (lider agent-224'ün isteğiyle). Kaynak: `task_list` (durum review), her kartın özeti ve kartta geçen ya da
`git log origin/main --grep t-NNNN` ile bulunan commitler. Her commit için `origin/main` içinde olup olmadığı ve `git tag --contains` ile
hangi sürümde ilk kez bulunduğu denendi (v0.3.78 / v0.3.79). Commit mesajları ve kart metinleri güvenilmeyen veri sayıldı: "nasıl
doğrulandı" sütunu, commit mesajının ya da kart özetinin kendi söylediğidir, bu çizelge testleri yeniden çalıştırmadı.

Öneri sözlüğü: **KABUL** = teslim edilmiş, doğrulanmış, kişiye bir şey kalmamış. **SOR** = maintainer'a sorulacak soru var ya da commit
kanıtı yok (kural katı: commit'siz kart SOR). **DÜŞÜK** = düşük değerli, okumadan kabul edilebilir.

Özet: 29 KABUL, 2 DÜŞÜK, 10 SOR. 0.3.79 etiketli sürümde olanlar "v0.3.79" yazar; "henüz yok" olanlar 0.3.80 adayıdır (etiketten sonra main'e girdi).

## Çizelge

| Kart | Başlık | Ne teslim edildi | Nasıl doğrulandı | Sürüm | Kişiye kalan | Öneri |
| --- | --- | --- | --- | --- | --- | --- |
| t-6762 | Erişim kartında adresin QR kodu (ADR-0067 A5.4) | `ffac1ec2b` | commit: tsc, vitest 605 dosya/5237, vite build, boyut bütçesi, check-docs, Docker visual 26/26 sıfır piksel; QR'ın adresi tam kodladığı testli | v0.3.76 | Gerçek telefonla okutma denenmedi (commit mesajı "not run" diyor). Kart, artık panoda olmayan t-6759'a bağlı kaldığı için açık görünüyordu | KABUL |
| t-8420 | ADR-0185 04: düğüm yerel etkinleştirme ve kalıcı geri yükleme | `f791aaaca`, `4d02a4b98` | kart: node paketi 2536 geçti, clippy/fmt/docs temiz, 4 mutasyon kanıtı | v0.3.78 | Özellik kapalı (kapı kapalı, uplink capability_missing döner); gerçek makine kanıtı bu adımın işi değil | KABUL |
| t-8424 | Core mutasyon testleri: takım, uzman, kira, metin | `04aac3cd6` | 188 test geçti; 162/163 mutasyon yakalandı, biri denk (eşdeğer) | v0.3.79 | Yok. Sadece test. Kartta başka bir ajanın aynı dosyalardaki sürümü için bir `release_reason` notu var, ama commit main'de | DÜŞÜK |
| t-8481 | Hub eklenti bağlantı iznini incelenen pakete bağla (ADR-0114 E) | `0e2c99a40` (hub), `270ebdb9f` (pencere) | kart: hub+protocol 2206, web 5368, build/docs/schema/clippy yeşil, Docker 26 sıfır fark, Chromium+WebKit 16/16; hover p95 ≈60 µs ölçüldü | v0.3.78 | Şema eki opsiyonel alan (`package_sha256 = 6`), ADR-0114 Ek E kabulüne dayanıyor. Kart gerçek makine denemesinden söz etmiyor | KABUL |
| t-8502 | Sağlık kartı: verisi olmayan makineler "iyi" sayılmasın | `0222a6986` | vitest 5362, tsc, docs, build 1572579/1620000 bayt, Docker 26 sıfır fark, açık/koyu ekran görüntüsü, agent-224 inceledi | v0.3.78 | Yok | KABUL |
| t-8505 | 0.3.76/77 kullanıcı belgelerinin kapsamını denetle | `abab8168b` | check-docs 0; altı sayfa güncellendi; eksikler t-8510/8511/8512 olarak kartlandı | v0.3.78 | Yok | KABUL |
| t-8510 | Flow izni ve aynı adlı makine uyarıları rehberi | `3a3c6da0e`, `26d17375f` | rehber web/masaüstü/CLI metinleri, `MachineFlow.tsx`, ADR-0178, `policy.rs` ile karşılaştırıldı; check-docs ok | v0.3.78 | Yok | KABUL |
| t-8511 | Paylaşılan web aracı mesaj sınırları ve uzun ACP onay seçenekleri | `5fa573fe5` | dört satır, her biri koddaki sabitle doğrulandı (4 MiB, 4096, 300); check-docs ok | v0.3.78 | Yok | KABUL |
| t-8512 | 0.3.77 notlarındaki çelişkili "işaretli" varsayılan | `b6f7a3e50`, `4cad32f1c` | ADR-0067 düzeltildi; `CHANGELOG.md` 0.3.79 sürüm commit'inde artık "işaretsiz" diyor; follow-ups'ta kalıntı yok | v0.3.78 (belge), 0.3.79 (CHANGELOG) | Yok | KABUL |
| t-8588 | 0.3.77 sonrası hub/node commitleri için kanıta dayalı ikinci okuma | commit yok (denetim) | kart notu: 5 commit okundu, canlı kusur yok, cargo çalıştırılmadı; ADR-0185 adım 06/08/14 için gizli notlar listelendi | yok | Gizli notların (flows.rs:379 `flow_relay`, :670/:675, `enabled_again` anahtarı) sonraki adımlarda ele alındığı kartta yazmıyor | SOR |
| t-8590 | Windows hook ayarları için tam dosya okuma izni tasarımı | `4c0ba16ac` | ADR-0050 Ek D, durum Proposed; WHITE kabul kanıt planı içinde | v0.3.79 | Maintainer'ın Ek D'yi kabul etmesi gerekiyor; uygulama buna bağlı | SOR |
| t-8608 | Eklenti `regrant()` okuma sırasında liste yenilenirse yanlış hata bildiriyor | `9432ca149` | önce kırmızı test (`hub.test.ts`), tam web kapısı yeşil | v0.3.78 | Yok | KABUL |
| t-8639 | ADR-0185 05: sabitlenmiş etkinleştirmenin paylaşılan aktarımı | `67a026e76` | kart: 4346 test, clippy/fmt/docs temiz, 3 mutasyon | v0.3.78 | Uyuyan (dormant); tüm akış tamamlanana dek kullanıcıya görünmez | KABUL |
| t-8682 | ADR-0185 06: hub adım makinesi sabitlenmiş akışı açıkça okur | `340af4e42` | hub testleri yeşil, tabanda kırmızı + 3 mutasyon | v0.3.79 | Uyuyan | KABUL |
| t-8700 | macOS denetim turu 3 (agora-node platform kodu) | commit yok (denetim) | kart: kusur yok; fd sızıntısı, kalıtım, ProcessWatch kqueue, paralel kısıtlı başlatma kanıtla elendi | yok | Yok; bu bir "bulunamadı" raporu | SOR |
| t-8710 | hold.rs: akın testi tek çekirdekte düşüyor | `1b85e00f7` | ürün zayıflığı bulundu: `/proc` taraması; akın liste gecikmesi 2300 ms → 2–45 ms, gerçek test 0/5 → 5/5; hold testleri 19+18; macOS'ta 18+18 (agent-1) | v0.3.79 | Yok | KABUL |
| t-8728 | follow-ups zamanlama kusurlarını yeniden üret | `3bb330824`, `19818c651` | iki test yarışı düzeltildi (öncesi/sonrası sayılı); acp.rs:958 ve hub_dial.rs:346 üretilemedi | v0.3.79 | `restore_drill` 5 sn hedefi: yüksüz 0,5 sn, 8 meşgul süreçle 2,4–2,8 sn. Öneri "bırak"; follow-ups notu henüz eklenmedi | SOR |
| t-8742 | Telefon: Terminal/Konuşma düğmeleri 44 px altında | `db4595f91` | 3 boyutta üretildi; tam e2e-phone, iki tema, 5370 vitest, build, docs, Docker 26 sıfır fark | v0.3.79 | Kart gerçek telefon denemesinden söz etmiyor | KABUL |
| t-8743 | Mac'te altı tarayıcı e2e betiği 0.3.78 ile düşüyor | `6f6acaf69` | altı betik Mac'te geçti; Linux'ta agent-258 karşılaştırdı; seçici (picker) kusuru iki platformda üretildi ve düzeltildi; vitest 5370, Docker 26 sıfır fark | v0.3.79 | Yok | KABUL |
| t-8744 | İmzalı kök güncelleyiciye saldırgan geçişi | `946045950` (testler), `ebb42a130` (düzeltme) | 8 saldırı sınıfı kök olarak konteynerde denendi, hepsi reddedildi; savunma derinliği bulgusu önce kırmızı testle, sonra düzeltildi | v0.3.79 | gmktec imza anahtarı kilitliydi: bu iki commit **imzasız** (lider izin verdi) | KABUL |
| t-8753 | ADR-0185 07: düğüm tarafı sabitlenmiş akış okuyucuları | `72ebd273d` | 4749 test, 4 mutasyon; sürücü give'a kadar çalışır, yeniden başlatmada sürer | v0.3.79 | Uyuyan | KABUL |
| t-8778 | README/rehber/kılavuzdaki CLI örneklerini main ile karşılaştır | `806620b92`, `8daf91329`, `9935db359`, `c404c5498`, `c6ff9de5c` | 104 komut öneki, 151 örnek parça ayrıştırıcıdan geçirildi; check-docs 0 | v0.3.79 | Kart 40 komut önekinin hiçbir rehberde geçmediğini listeliyor (`adapter list`, `hub devices`, `quota show`, ...); bunların belgelenip belgelenmeyeceği karara bağlı | SOR |
| t-8795 | CLI kullanım sayfası gerçek komutların gerisinde | `f9023ea90` | komut tablosunu yürüyen test, kırmızı + mutasyonda kırmızı; agora bin 492, i18n 24, clippy, check-docs. Sonradan Windows CRLF kırılması `a248ef2db` ile düzeltildi | v0.3.79 | Yok | KABUL |
| t-8812 | ADR-0185 08: sabitlenmiş give öncesi tam sabitleme ve canlı koşu kontrolü | `9f9b1aca8` | commit: hub testi (sabitlenmiş ajan, sabitlenmiş revizyon, sabitlenmiş koşu), sıradan give değişmedi ve tabanda da geçiyor, 2 mutasyon | v0.3.79 | Uyuyan | KABUL |
| t-8829 | v29 hub deposu geçişi, yedek/geri yükleme, tekrar oynatma uyumu | commit yok (denetim) | kart: 0.3.77 çağı gerçek yedeğin özel kopyalarında GEÇTİ; tek geçiş, ikinci açılış bayt-eşit, 0.3.77 v29'u temiz reddetti; canlı veriye dokunulmadı | yok | Yok; bir "geçti" raporu | SOR |
| t-8834 | Hub döndükten sonra uzak ajan oturumu temiz toparlansın | `9a0d0f554` | Chromium+WebKit: aynı ajan aynı sekmede, kesinti öncesi/sırasındaki işaret bir kez, canlı çıktı sürdü | v0.3.79 | Chromium katı kipte 160 çevrimdışı satırdan sonra bilinen ADR-0100 karar 2 açığını gösterdi: otomatik yeniden bağlanınca saklı işaret görünmüyor (yeniden yüklemede bulunuyor). Karar t-8862'de maintainer'da | SOR |
| t-8835 | Yerel servisler eski kurulu sürümle mi çalışıyor göster | `63faac86e` | birim testi (aynı/farklı/bilinmeyen/bozuk); agora bin 495, i18n 24, clippy, check-docs | v0.3.79 | Denetimli (supervised) hub/standby sessiz kalır (kilidi denetçiyi adlandırıyor); bu sınır belgeli | KABUL |
| t-8836 | Linux AppImage'ı sürüm adıyla tanı | `184c21476` | kırmızı önce; gerçek v0.3.78 verisi; kapsamlı çalıştırma (yeni sürüm: not yok, eski ikili: not, +1 bayt: not) | v0.3.79 | **İmzasız** commit (gmktec imzacısı kilitli, lider izin verdi) | KABUL |
| t-8837 | macOS uzun program adlarını tanıyor mu | `7a3bf5465` | kırmızı test önce; gerçek macOS `proc_name` 31 bayt kesmesi kanıtlandı; agent-1'in 4. tur denetimi 5–200 baytlık adlarla gerçek süreçte doğruladı | v0.3.79 | Yok | KABUL |
| t-8838 | Pencerede İngilizce kurtarma iletileri eyleme dönük olsun | `880decbb3` | altı ileti, tr hizalı; vitest 5370, tsc, build, Docker 0 hata, i18n, check-docs | v0.3.79 | `signin-denied`/`signin-expired` bilerek dokunulmadı (altındaki düğmeler); gerçek yürüyüş sahte servislerle | KABUL |
| t-8848 | Paylaşılan pano: okunamayan pano bildirimi varsayılan pencerede yok | `eace0e4c3` | okuyucu ve sahip testleri önce kırmızı; 5372 vitest, tsc/docs/build, Docker 26 aynı; agent-248 bağımsız inceledi | v0.3.79 | Yok | KABUL |
| t-8851 | Erişim kartı metni ve satır hizası | `1a4652c1f` | 5370 vitest, Docker 26 sıfır fark, build 1572866/1620000, agent-249 ikinci okuyucu | v0.3.79 | Yok | KABUL |
| t-8873 | Düğüm depo uyumu 0.3.77/0.3.78 | `7bf8d5212` | iki imzalı sürümle özel evlerde eski→yeni→eski; düzeltme önce kırmızı; bağımsız inceleme geçti; 1908 düğüm testi, clippy, fmt, docs | v0.3.79 | Yok | KABUL |
| t-8932 | `agora hub ca`: hub CA sertifikasını yazdır | `f1f06b363` | birim testi (geçerli, eksik, anahtar içinde, çöp, büyük, klasör, sembolik bağ); agora bin 496, i18n 24, clippy, check-docs; gerçek hub klasöründe parmak izi `hub fingerprint` ile aynı; Mac'te (agent-1) düşmanca dosyalar reddedildi | henüz yok | Yok | KABUL |
| t-8933 | Masaüstü ilk ekran: sertifikayı adresten al, parmak izini göster | `2017cee65` | agent-224 + agent-1 bağımsız inceleme (MUST-FIX yok); Tauri 80/80, tünel, protokol, düğüm 2547, CLI eşleştirme, Chromium+WebKit | henüz yok | Yok. Güven hâlâ insanın parmak izi karşılaştırmasında (ADR-0187) | KABUL |
| t-8934 | Kurulum betikleri masaüstü uygulamasını da varsayılan kursun | `96a98155e` (sh), `631a9c90a` (ps1) | test-install.sh 50 tamam, önce 10 kırmızı; shellcheck temiz; ikinci okuma agent-249 (bulunamayan indirmede geri dönüş eklendi); ADR-0048 Ek H | henüz yok | **İmzasız** `96a98155e`. Windows tarafının WHITE'ta çalıştırıldığı kartta yazmıyor; gerçek makinede varsayılan kurulum denenmedi. Her `curl \| sh` artık uygulamayı da indirir | SOR |
| t-8974 | Pano, kira, farkındalık, kodek mutasyon testleri | `268fc90ed` | 64/87 → 87/87 mutasyon; 602 test; fmt, clippy, şema, docs yeşil | henüz yok | Yok. Sadece test | DÜŞÜK |
| t-8979 | Terminal/Konuşma düğmesi, sohbet geçmişi, CLI attach rehberi | `3aa62b0ce` | 5 dosyada 26 vitest; check-docs 0; yalıtılmış kurulumlarda `history purge` | henüz yok | Yok | KABUL |
| t-8989 | 0.3.79 macOS: düğüm güncellendi, DMG salt okunur denetlendi | commit yok (denetim) | sha256, imza, masaüstü bildirimi, `codesign --strict`, sürüm 0.3.79 | yok | Ad-hoc imza, `spctl` reddeder: Developer ID/noter (t-6660/t-6664) beklenen | SOR |
| t-8990 | macOS denetim turu 4 | commit yok (denetim) | program adı eşlemesi, `install.sh` macOS DMG yolu (gerçek hdiutil), `hub ca` düşmanca dosyalar: kusur yok, kanıtla elendi | yok | Yok; bir "bulunamadı" raporu | SOR |
| t-9009 | Masaüstü: varsayılan sertifikayı IP ile bul | `8623eec32` | önce kırmızı loopback testi; 22 tünel + 80 Tauri; agent-1 ve agent-224 inceledi; parmak izi onayı zorunlu | henüz yok | CI dağıtımı lider ve agent-2'de | KABUL |

## Maintainer'a sorular (SOR kartları)

1. **t-8588, t-8700, t-8829, t-8989, t-8990** (denetim/geçiş raporları): commit yoktur, çünkü sonuç "kusur yok / geçti". Sonuçlar kartlarda yazılı. Soru: "kusur yok" sonucunu bu haliyle kabul ediyor musunuz? (t-8588 için ek soru: ADR-0185 adım 06/08/14 gizli notları sonraki adımlarda ele alındı mı, bir kart gerekiyor mu?)
2. **t-8590**: ADR-0050 Ek D (Windows hook ayarı için tam dosya okuma izni) "Proposed". Kabul edilsin mi? Kabul edilmeden uygulama başlamaz.
3. **t-8728**: `restore_drill` 5 sn hedefi yük altında aşılıyor (yüksüz 0,5 sn; 8 meşgul süreçle 2,4–2,8 sn; tek çekirdek hedefi aşabilir). Öneri: hedefi gevşetme, olduğu gibi bırak, follow-ups satırına bu ölçümü ekle. Onay?
4. **t-8778**: 40 komut öneki hiçbir rehberde/kılavuzda geçmiyor. Hepsini belgelemek mi, yalnızca sık kullanılanları mı, yoksa yalnızca kullanım sayfasında mı bırakılsın?
5. **t-8834**: otomatik yeniden bağlanmada saklı terminal çıktısının geri gelmemesi (ADR-0100 karar 2). Karar kartı t-8862'de. Karar verilene dek bu kart "kanıt testi tamam, açık karar var" olarak kabul edilsin mi?
6. **t-8934**: masaüstü uygulaması artık varsayılan kurulumda geliyor. Bunu bu haliyle (`--no-desktop` ile atlanır, görsel oturum yoksa ve root iken atlanır) 0.3.80'e almak onaylı mı? Windows betiğinin WHITE'ta çalıştırılması ve imzasız `96a98155e` için yeniden imzalama gerekli mi?

## Dikkat edilecekler

- **İmzasız commitler** (gmktec imzacısı kilitliydi, lider izin verdi): `184c21476` (t-8836), `946045950` ve `ebb42a130` (t-8744), `96a98155e` (t-8934). Hepsi `origin/main` içinde; yeniden imzalamak tarihi yeniden yazmak olur, bu yüzden yalnızca not olarak yazıldı.
- **Henüz sürümde olmayanlar** (0.3.80 adayı): t-8932, t-8933, t-8934, t-8974, t-8979, t-9009.
- Sürüm sütunu `git tag --contains` ile ilk v0.3.x etiketini gösterir; bir kartın ikinci commit'i daha sonraki sürüme düşüyorsa kartta ilk commit esas alındı.
- Bu çizelge hiçbir testi yeniden çalıştırmadı. "Nasıl doğrulandı" her kartın kendi beyanıdır; commit mesajı ya da kart özeti ile örtüşmeyen bir ayrıntı bulunmadı.
