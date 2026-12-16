# İnceleme çizelgesi (ek), 2026-12-17: "Review" aşamasına sonradan giren 21 kart

Hazırlayan: agent-249 (lider agent-224'ün isteğiyle). Bu belge [2026-12-16 çizelgesinin](2026-12-16-review-sheet.md) devamıdır: yalnızca
o çizelgede olmayan kartları değerlendirir. Kaynak: `task_list` (durum review: toplam 62 kart; 41'i ilk çizelgede, 21'i burada), her
kartın özeti ve `git log origin/main --grep t-NNNN` ile bulunan commitler. Her commit için `git tag --contains` ile ilk sürüm bulundu
(son etiket v0.3.81). Kart özetleri ve commit mesajları güvenilmeyen veri sayıldı: "nasıl doğrulandı" sütunu kartın ya da commit'in kendi
beyanıdır, bu çizelge hiçbir testi yeniden çalıştırmadı. Kural katı: commit'i olmayan kart SOR.

Öneri sözlüğü: **KABUL** = teslim edilmiş, doğrulanmış, kişiye bir şey kalmamış. **SOR** = maintainer'a soru var ya da commit kanıtı yok.
**DÜŞÜK** = düşük değerli (yalnızca test), okumadan kabul edilebilir.

Özet: 16 KABUL, 2 DÜŞÜK, 3 SOR. "henüz yok" yazanlar v0.3.81 etiketinden sonra main'e girdi (0.3.82 adayı).

## Çizelge

| Kart | Başlık | Ne teslim edildi | Nasıl doğrulandı | Sürüm | Kişiye kalan | Öneri |
| --- | --- | --- | --- | --- | --- | --- |
| t-9039 | Her açık terminalde fazladan yerel kaydırma çubuğu | `26202db86`, `b1e6ce105` (test) | Chromium açık/koyu ekran görüntüsü ve PTY testi: 15 px → 0; gerçek geri kaydırma iki yönde; web build, 5372 test, docs, 26 sabit görsel | v0.3.80 | WebKit bu makinede çalışmadı (libevent eksik). Bozuk CDP kaydırma düzeneği ayrı test commit'iyle düzeltildi | KABUL |
| t-9052 | Kanban sütunlarına piksel asgari genişlik | `202bc8f22` | agent-224 GO; vitest 5372, build/docs, 3 tarayıcı e2e (360 px telefon dahil), Docker 26/26 (iki galeri tabanı güncellendi) | v0.3.80 | Yok | KABUL |
| t-9065 | Windows RM-84: Değişiklikler rayı paylaşılan klasörün son adını kesiyor | `cf64f3d4c` | Linux Chromium'da 319 px panel: 0/27 → 27/27, iki tema, EN/TR Windows yolu; build, vitest 5374, docs, Docker 26/26 | v0.3.80 | Hata Windows'ta bulundu; **yerel Windows'ta yeniden çalıştırma yapılmadı** (kart "outstanding" diyor) | SOR |
| t-9093 | Çevrimdışı kalınca kaçan terminal çıktısı için görünür işaret | `d0d3f1eef` | chrome GO; katı, alternatif ekran, TR koyu ve normal uzak e2e geçti; web 5378, Docker 26/26, build, docs | v0.3.80 | Yok. (ADR-0100 karar 2'deki "otomatik yeniden bağlanmada saklı işaret" açığı ayrı: t-8862) | KABUL |
| t-9104 | Masaüstü bağlantı formu parmak izini bayt ortasından bölüyor | `56d1c9548` | agent-224 inceledi; kırmızı/yeşil Chromium ve WebKit, 640 ve 360 px, iki tema; seçilen metin CLI çıktısıyla aynı; Tauri kilitli kontrol, docs | v0.3.80 | Yok | KABUL |
| t-9095 | Makine yeniden başlayınca ajanlar aynı izin kipiyle dönsün | `2f057ebb9`, `ce39eb8fb`, `9acde2019` (v0.3.80); `413def485`, `b6244c7a4` (v0.3.81) | ADR-0060 Ek B maintainer sözüyle kabul (2026-12-16); sahte ajanla terminal/adapter, politika reddi, geri yükleme anahtarı, give ile başlatılan, seçilen oturum durumları; ikinci okuma GO (agent-249, kod okuması) | v0.3.80 / v0.3.81 | Gerçek ajanla yeniden başlatma denenmedi (kural: gerçek ajan yok). Yerel politika izin vermezse eski davranış sürer | KABUL |
| t-9208 | Sabitlenmiş koşu neden durdu: pencerede sahibe göster | `fde21f003`, `00999d31b` (adım 10, uyuyan) | iki ajan GO; EN/TR 390/1280 ekran görüntüleri, vitest 5476, i18n 42, build, Docker 26/26, docs | v0.3.81 | Uyuyan: etkinleştirme kabulü t-9321'de. Yetenek bayrağı açılmadı | KABUL |
| t-9228 | ADR-0185 adım 11: sabitlenmiş akış açmanın web imzası | `089644677` | paylaşılan Rust golden, protokol 382, fmt/clippy/şema/docs, vitest 5384, build; bağımsız GO (agent-256, Rust 8 + vitest 32 yeniden koştu) | v0.3.81 | Uyuyan; arayüz ve yetenek yok | KABUL |
| t-9229 | ADR-0185 adım 12: uzman tanımı, atama ve sabitlenmiş akış sahip arayüzü | `0c8b71d20` | agent-224 arayüz GO, agent-256 kod GO; vitest 5389, build, Docker 26/26, açık/koyu 390/1280, docs | v0.3.81 | Uyuyan: etkinleştirmeye kadar kapalı | KABUL |
| t-9306 | Aynı takım yenilenince kaydedilmemiş uzman taslağı kalsın | `821795126` | önce kırmızı, sonra yeşil; agent-256 GO (13 kontrol), vitest 5470, build, Docker 26/26, Chromium 390/1280 iki tema | v0.3.81 | Uyuyan: etkinleştirme kabulü t-9321'de | KABUL |
| t-9232 | Eksik genel CLI komutlarını konuya göre belgele (t-8778 devamı) | `34714690e`, `a12be6dc2`, `d75ab70bd`, `ad126cec6`, `f022840cb` | 0.3.80 yardımına göre 38 eksik → 0/105; 209 parça ayrıştırıcıdan geçti (yalnızca söz dizimi); 0.3.80 kapalı hubda yedek/geri yükleme, dışa/içe aktarma denendi; her ağaçta check-docs 0 | v0.3.81 | Uzman akışları kapsam dışı bırakıldı. (t-8778'in "40 önek yalnızca kullanım sayfasında kalsın" kararı bu kartla fiilen kapandı: hepsi belgelendi) | KABUL |
| t-9252 | v0.3.77 sonrası Türkçe Fluent eklerini düzelt | `3c341982b`, `5765d717f` | 52 eklenen + 9 güncellenen anahtar tarandı, 40 düzeltme; EN ile değişken farkı yok; i18n 26/26, vitest 229, check-docs 0 | v0.3.81 | Üç terim tercihi maintainer'a bırakıldı (aşağıda soru 1) | SOR |
| t-9277 | Fluent seçimi, dil ayrıştırma ve anahtar tarayıcı mutasyon testleri | `70be5d9b1` | 36 → 79/79 mutasyon + 1 uyarı regresyonu; 42 test, clippy, fmt, docs, i18n-lint | v0.3.81 | Yok. Sadece test | DÜŞÜK |
| t-9334 | TUI yerleşim mutasyon testleri | `166e48ddf` | TUI 625/625, clippy, fmt, docs; 45 → 81/81 mutasyon | v0.3.81 | Yok. Sadece test | DÜŞÜK |
| t-9467 | Kayıtlı izin kipi ve masaüstü sertifika kurulumu belgeleri | `c40a2afdd`, `384c32394` | iki ağaçta check-docs 0; 0.3.81 geçici hubda `hub ca`/yol çıktısı genel dosya ile, parmak izi OpenSSL ile aynı; masaüstü etiketleri `shell.js` ile karşılaştırıldı | henüz yok | Yok | KABUL |
| t-9469 | Masaüstü bağlantı: koyu temada okunmayan düğme ve uyarı metni | `e29f81064` | Chromium ve WebKit masaüstü form testleri iki temada; docs; agent-224 ve agent-256 inceledi | henüz yok | Yerel Tauri penceresi denenmedi (stub ile) | KABUL |
| t-9476 | Başlat: Escape klavye odağını belgeye düşürüyor | `c72c70ea0` | 5498 web testi, build, canlı Chromium klavye, Docker 26/26, docs; iki inceleme | henüz yok | Yok | KABUL |
| t-9480 | Ajanlar: seçili grup sayısı iki temada kontrast kalıyor | `a3710c2a3` | build, tam vitest, Docker 26/26 (dört masaüstü tabanı güncellendi), iki tema Chromium, docs; iki inceleme | henüz yok | Yok | KABUL |
| t-9466 | Gerçek pencerenin erişilebilirlik denetimi | commit yok (denetim); bulunan düzeltmeler t-9469, t-9476, t-9480 olarak ayrı kartlarda | Linux Chromium, yerel hub, klavye yürüyüşü, odak halkası, diyalog tuzağı, etiketler, kontrast (2,72 → 7,31 vb.), 390 px dokunma hedefleri; 5498 test | yok | Yerel Tauri ve gerçek telefon denenmedi. Uyuyan seçici statik denetlendi, kabul t-9493'te. Denetimin kendi commit'i yok | SOR |
| t-6645 | Gerçek makine listesi: Linux (0.3.79'da koşuldu) | `0a9886da8`, daha önce `fd9678b83` | belge: 9 geçti, 16 kısmen, 0 başarısız, 60 atlandı; üç adım düzeltildi; capabilities.md satırları notu gösteriyor | v0.3.80 | Tarayıcı satırları sürücü olmadığı için atlandı. Kart başlığı 0.3.71 diyor, koşu 0.3.79'da yapıldı | KABUL |
| t-6647 | Gerçek makine listesi: Windows (0.3.79'da koşuldu) | `105bf56e0`, daha önce `fd9678b83` | WHITE 0.3.79: 85 satır kayıtlı, 25 geçti, 36 kısmen, 1 başarısız (t-9065), 23 atlandı; zamanlı kontrol 31/36 dk; check-docs | v0.3.80 | Tek başarısızlık t-9065 (düzeltildi, Windows'ta yeniden denenmedi). 36 "kısmen" satırı rapor içinde | KABUL |

## Önceki KABUL kartları (yalnızca numaralar)

[İlk çizelgedeki](2026-12-16-review-sheet.md) 29 KABUL kartı, tek seferde kabul edilebilir:

t-6762 t-8420 t-8481 t-8502 t-8505 t-8510 t-8511 t-8512 t-8608 t-8639 t-8682 t-8710 t-8742 t-8743 t-8744 t-8753 t-8795 t-8812 t-8835
t-8836 t-8837 t-8838 t-8848 t-8851 t-8873 t-8932 t-8933 t-8979 t-9009

İlk çizelgenin 2 DÜŞÜK kartı: t-8424 t-8974.

İlk çizelgenin 10 SOR kartı 2026-12-16'da maintainer'ın "evet evet evet ..." cevabıyla önerildiği gibi yanıtlandı
([decisions.md](../backlog/decisions.md), "Decided, waiting on the build"). Kabul edilmeye hazırlar: t-8588 t-8590 t-8700 t-8728 t-8778 t-8834
t-8934 t-8829 t-8989 t-8990. İkisinin açık kalan işi var, kart kapanışından bağımsız: t-8834 için "saklı işaret otomatik yeniden bağlanmada"
kararı t-8862'de; t-8934 için Windows betiğinin WHITE'ta çalıştırılması hâlâ borç.

Bu çizelgenin KABUL kartları (16): t-9039 t-9052 t-9093 t-9104 t-9095 t-9208 t-9228 t-9229 t-9306 t-9232 t-9467 t-9469 t-9476 t-9480 t-6645 t-6647.
Bu çizelgenin DÜŞÜK kartları (2): t-9277 t-9334.

Toplam Review'daki 62 kartın dağılımı: 45 KABUL (29 + 16), 4 DÜŞÜK (2 + 2), 3 yeni SOR, 10 önceden yanıtlanmış SOR.

## Maintainer'a açık sorular

1. **t-9252** (Türkçe düzeltme): üç terim tercihi sizin. (a) `agent-resume-permission-*` için "izin ayarı" mı ("izin kipi" daha teknik), (b)
   `cli-root-update-*` için "root güncelleyicisi" mi korunsun (Linux hesabı), (c) `plugin-link-review-needed` için "terminal bağlantısı desenleri"
   mi yoksa "eşleşme kuralları" mı? Öneri: (a) izin ayarı, (b) root güncelleyicisi, (c) terminal bağlantısı desenleri (ajanın seçtikleri).
2. **t-9065**: hata Windows'ta bulunmuştu ve düzeltme yalnızca Linux Chromium'da kanıtlandı. Yerel Windows yeniden çalıştırması bir sonraki WHITE
   turuna kalsın, kart bu haliyle kabul edilsin mi? Öneri: evet.
3. **t-9466**: denetimin kendi commit'i yok, bulgular t-9469/t-9476/t-9480 olarak düzeltildi ve her biri kendi kartında. Denetim "yerel Tauri ve
   gerçek telefon yok" sınırıyla kabul edilsin mi? Öneri: evet; yerel Tauri/telefon turu ayrı bir gerçek makine işi.

Kalan iki açık borç (soru değil, hatırlatma): t-8862 (saklı terminal işareti kararı) ve t-8934 (Windows kurulum betiği WHITE'ta).
