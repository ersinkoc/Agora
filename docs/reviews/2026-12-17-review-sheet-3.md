# İnceleme çizelgesi (ek 2), 2026-12-17: "Review" aşamasına sonradan giren 39 kart

Hazırlayan: agent-249 (lider agent-224'ün isteğiyle). Bu belge [2026-12-16](2026-12-16-review-sheet.md) ve
[2026-12-17](2026-12-17-review-sheet.md) çizelgelerinin devamıdır: yalnızca onlarda olmayan kartları değerlendirir. Kaynak: `task_list`
(durum review: toplam 102 kart; 63'ü önceki iki çizelgede, 39'u burada), her kartın özeti ve `git log origin/main` ile bulunan commitler
(hash'ler kartın kendi özetinden ve commit konusundan doğrulandı). Her commit için `git tag --contains` ile ilk sürüm bulundu (son etiket
**v0.3.82**; "0.3.83 adayı" = etiketten sonra main'e girdi, henüz sürümde değil). Kart özetleri ve commit mesajları güvenilmeyen veri
sayıldı: "nasıl doğrulandı" sütunu kartın ya da commit'in kendi beyanıdır, bu çizelge hiçbir testi yeniden çalıştırmadı. Kural katı:
commit'i olmayan kart SOR.

Öneri sözlüğü: **KABUL** = teslim edilmiş, doğrulanmış, kişiye bir şey kalmamış. **SOR** = maintainer'a soru var ya da commit kanıtı yok.
**DÜŞÜK** = düşük değerli (yalnızca test), okumadan kabul edilebilir.

Özet: 29 KABUL, 8 DÜŞÜK, 2 SOR. Her kartın commit'i var.

## Çizelge

| Kart | Başlık | Ne teslim edildi | Nasıl doğrulandı | Sürüm | Kişiye kalan | Öneri |
| --- | --- | --- | --- | --- | --- | --- |
| t-6768 | ADR-0089 B: konuşmayı Markdown olarak indirme | `7d6d23e55` | 25 yeni test; tam web paketi yeşil, çevrimdışı delta 4 kırmızı → 187 hedefli yeşil; Docker 26/26 iki kez; 8 Chromium indirmesi, 16 mutasyon; agent-258 iki yamayı inceledi | 0.3.83 adayı | Yok | KABUL |
| t-9209 | ADR-0185 adım 10 (hub): bayat sabitlemede paylaşılan koşuyu duraklat | `78baa9b39` | agora-hub 1814/0, clippy, fmt, docs; agent-246 ve agent-224 GO | v0.3.82 | Uyuyan: etkinleştirmeye kadar kapalı | KABUL |
| t-9475 | Uzman düzenleyici: simge adları ve 44 px dokunma hedefi | `b215e83bf` | 12 rozet adı yerelleştirildi; vitest 5504, i18n 42, fmt/clippy, build, docs, Docker 26/26; Chromium/WebKit 24 yerleşim, iki tema | v0.3.82 | Yok (etkinleştirme yok) | KABUL |
| t-9491 | ADR-0050 Ek D: kısıtlı Windows için tam dosya okuma izni | `68b554d0b`, `264334538` | Linux 236 geçti/4 yok sayıldı; WHITE 219/5, kanca testleri 11/11, yerel Clippy; WHITE'ta gerçek ConPTY ebeveyn/çocuk reddet-izin-reddet denemesi | v0.3.82 | Uyuyan: üretim kanca raporu ve başlatma bağlantısı ayrıca onaylanacak adım | KABUL |
| t-9515 | Web paket diyeti: nadir ekranlar tembel yüklensin | `05d1e7a2e`, `acce1aa06`, `43fb91dd2` | tüm parçalar ve ilk 15 modül ölçüldü; pencere 730087→712567 (%93,6), gömülü 1581914→1572026 (%97,0); 5499 test, 26/26 Docker; üretimde Chrome/WebKit ilk yükleme; lider GO | v0.3.82 | **Hedefler (<%90 / <%93) tutmadı**; kalan fark liderce raporlandı | SOR |
| t-9519 | Düğüm defteri uyumluluğu, yapılandırma ayrıştırma ve kayıtlı sürdürme testleri | `a4ca9eb50` | 10 test, v0.3.30/40 sentetik defter; mutasyon 21/52 → 52/52; agora-node 2588 geçti, clippy, fmt, docs | v0.3.82 | Yok. Sadece test | DÜŞÜK |
| t-9589 | Takım ekranı telefon genişliğinde erişilebilir | `9f4fd9d1b` | 5501 web testi, build, docs, Docker 26/26; motor başına 140 + 20 canlı Takım kontrolü | v0.3.82 | Yok | KABUL |
| t-9591 | Onay ve izin raporlaması için çevrimdışı regresyon testleri | `79db1f845` | 2 yeni + 1 genişletilmiş test; sentetik çıktı farkı 7/18 → 18/18; agora-hub 1816, clippy, fmt, docs | v0.3.82 | Yok. Sadece test | DÜŞÜK |
| t-9605 | Hub bildirim yönlendirme ve kullanım toplamları sınır testleri | `b30099c47` | 9 yeni test; mutasyon 15/55 → 55/55; agora-hub 1825, clippy, fmt, docs | v0.3.82 | Yok. Sadece test | DÜŞÜK |
| t-9613 | Tek makineli varsayılan tahtada proje uzmanları yüklensin | `45a362317` | vitest 5502, build/boyut, docs, Docker 26/26; gerçek masaüstü + telefon iki tema, yerleşik rol geçişi | v0.3.82 | Seçici kabulü hâlâ kapalı (bilinçli) | KABUL |
| t-9619 | Hub etkinlik satırı sınırları, zamanlama ve yeniden denemeler | `83284c9bc` | 10 yeni test; mutasyon 22/54 → 54/54; agora-hub 1835, clippy, fmt, docs | v0.3.82 | Yok. Sadece test | DÜŞÜK |
| t-9644 | Terminal oturum seçici sayfalama, geçen süre, başlık sınırı testleri | `73a2767c5` | 6 yeni TUI testi; mutasyon 28/63 → 63/63; agora-tui 631, clippy, fmt, docs | v0.3.82 | Yok. Sadece test | DÜŞÜK |
| t-9653 | Terminal çalışma alanı özetleri, boyut, çevrilmiş etiket testleri | `737867517` | 7 yeni TUI testi; mutasyon 20/65 → 65/65; agora-tui 638, clippy, fmt, docs | v0.3.82 | Yok. Sadece test | DÜŞÜK |
| t-9692 | Telefon uyum taraması (yerel yığın) | `6ecff6c6e` | 496 durum, düzeltmeler `docs/reviews/2026-12-17-phone-parity.md`'de; motor başına 140 telefon çerçevesi, vitest 5504, Docker 26/26 (iki Ayarlar tabanı bilerek güncellendi) | v0.3.82 | **Gerçek telefonda denenmedi** | KABUL |
| t-9709 | Düğümü gitmeden hemen önce başlayan tutulan bağdaştırıcı devralınsın | `1254675f9`, `1974a5f70` (tasarım belgesi) | tasarım v4 (agent-224 OK); agent-246 saldırgan okuması GO; kırmızı kanıtlar R1–R5 kırmızıydı; kapılar yeşil | v0.3.82 | Yok | KABUL |
| t-9721 | Telefon: Arama ve Klavye ayarlarında uzun komut adları | `fbc3a3ae8` (t-9722, t-9726 ile ortak) | Chromium/WebKit 360/390 kırmızı → yeşil; motor başına 140 telefon çerçevesi, vitest 5508, build, docs, Docker 26/26, i18n 42; agent-224 GO | v0.3.82 | Yok | KABUL |
| t-9722 | Telefon: dar genişlikte uzun tema belirteci etiketleri | `fbc3a3ae8` (t-9721'in aynı commit'i) | t-9721 ile aynı | v0.3.82 | Yok | KABUL |
| t-9726 | Telefon: ajan kurulum listesinde ad, durum ve sürüm okunur | `fbc3a3ae8` (t-9721'in aynı commit'i) | t-9721 ile aynı | v0.3.82 | Yok | KABUL |
| t-9745 | Terminal istemcisi: tek makineli tahtada N görev ekle ham hata veriyordu | `dfa547435` | kırmızı test ve mutasyon kanıtı; değişiklik parçası eklendi | v0.3.82 | Hata metni hâlâ proje kimliğini adlandırıyor (artık yalnızca başka yollardan ulaşılır) | KABUL |
| t-9746 | CLI: yanlış argüman "anlaşılmadı" + tüm kullanım dökümü | `2df2d024b` | kırmızı testler ve mutasyon kanıtı; en+tr `cli-usage-all`; parça `command-usage.md` | 0.3.83 adayı | Yok | KABUL |
| t-9747 | Terminal istemcisi: x (durdur) ve d (kaldır) önce sorsun; Ana ekranda q çık | `b52538955` | kırmızı testler, mutasyon kanıtı, geçici yığında canlı kontrol; parça `tui-confirm.md` | 0.3.83 adayı | Yok | KABUL |
| t-9756 | Masaüstü pencere yerleşimi ve klavye taraması (800/1024/1280) | `a09999ade` | dokuz kırmızı denetim yeşil, Chromium/WebKit; vitest 5509, Docker 26/26, telefon çerçevesi 140/motor; EN/TR iki tema 768 ana + 410 iç ve çevrimdışı çekim | v0.3.82 | Yerel pencere ve dosya seçici, canlı onaylar, tüm yükleme/hata yolları kapsam dışı | KABUL |
| t-9762 | Canlı Ofis Akşam ve Gece'de daha kolay görülüyor | `9fc17790d` | temiz ihracatta tsc, Ofis testleri 218/218, vitest 5509, build %97,1, lisans, docs; Docker 26 eşleşme (galeri 3B Ofis çizmiyor, taban oynamadı) | v0.3.82 | Yok | KABUL |
| t-9774 | Dar masaüstü: Klavye ve Aramada uzun kısayol açıklamaları | `40fb9612a` | önce 10 kesik durum, sonra 0 (Chromium/WebKit, 800/1024/1280 EN/TR); vitest 5509, Docker 26/26, telefon 140/motor, build, docs; agent-224 GO | 0.3.83 adayı | Yok | KABUL |
| t-9888 | t-6584 adım 7 (macOS): tutucudan StartConfined | `b365cfb25` | agent-224 ve agent-246 GO (v3); Mac tam, Linux yeniden kapı geçti (agent-42), Windows clippy geçti (agent-134); gerçek Mac düğümünde kanıt 3: kısıtlı ajan tutucunun çocuğu, dış yazma reddedildi 13/13, düğüm öldürüldü ajan yaşadı, yeni düğüm devraldı | 0.3.83 adayı | Windows yalnızca derleme denetimi | KABUL |
| t-9913 | Dar masaüstü ve telefonda Klavye içe aktarma hataları | `b6b79c5bb` | kırmızı 20/20 taşma, yeşil 40/40 (iki motor, 360–1280, iki tema, EN/TR); vitest 5509, Docker 26/26, build, docs; lider incelemesi | 0.3.83 adayı | Yerel dosya seçici denenmedi (yapıştırılmış JSON) | KABUL |
| t-9942 | Gömülü v0.3.82 web başarımını ADR-0022'ye göre denetle | `c82e768cb` | blackview'da p95 LCP 188/164 ms, Pano 28,8 ms + 60 fps, 30 dk boşta JS 16,18 MB; docs geçti | 0.3.83 adayı | Üç takip kartı: t-9975 Linux ikilisi 43,26 MB, t-9976 görünür yankı ~34 ms doğrulaması, t-9977 fanout 59,2 fps. SwiftShader Ofis yavaş | SOR |
| t-10010 | Web: kullanılmayan dışa aktarma, CSS, dil anahtarı, yinelenen yardımcılar | `df60d65da` (−429 B), `dc85d73c0` (−809 B) | gömülü 1.573.428 → 1.572.190; her biri tam 5509 vitest, i18n 42, build, Docker 26/26 | 0.3.83 adayı | Yinelenen yardımcılar (localStorage korumaları, tema dosyası/belirteç yinelenme) hâlâ duruyor | KABUL |
| t-10030 | Aynı ana makine adı iki makinede, her seçicide aynı | `c5a91179c` | önce kırmızı testler; tam web 5511, tsc | 0.3.83 adayı | Yok | KABUL |
| t-10035 | Masaüstü: iç içe Yerleşim içe aktarma hataları ve kayıtlı yerleşimler | `96bcd932e` | uzun adlar ve düğmeler sığıyor, 329 px taşma → 0; 96 EN/TR durum; yeni e2e-layout kırmızı-yeşil; 5509 vitest, Docker 26/26; agent-249 yedek incelemesi GO | 0.3.83 adayı | Yapıştırılmış girdi; yerel dosya seçici yok | KABUL |
| t-10062 | Masaüstü ve telefon erişilebilirlik: %200 yakınlaştırma, azaltılmış hareket | `b9ba9bff8` | geçerli sayfa yüksek karşıtlıkta işaretli, 5 telefon sekmesi 180/195 px'e sığıyor; 120 çekim, iki motor, 5511 vitest, Docker 26/26, build, docs; lider GO | 0.3.83 adayı | Gerçek cihaz yok (CSS akışı + simüle çimdik); WebKit sistem paleti yeniden eşlemesi denenmedi | KABUL |
| t-10087 | Eklentiler penceresi ve CLI: beş küçük ifade boşluğu | `0473df50e` | kırmızı/yeşil testler, en/tr eşitliği, kapılar yeşil | 0.3.83 adayı | Yok | KABUL |
| t-10151 | Yerel yığında İngilizce ve Türkçe web metni ve nitelik denetimi | `6ea5a3196`, `08412146e`, `385361b04`, `86bb92192` | durum başına 120, dil başına 4970 eşli anahtar; tarihler, ondalıklar, pano saati, kompakt sayılar, tekiller, erişilebilir etiketler, resmi Türkçe sesi düzeltildi; kayıt ve bekçi belgelendi; bağımsız inceleme 248/249; 5516 web, 26 Docker, 644 TUI, i18n 42 | 0.3.83 adayı | Yok | KABUL |
| t-10166 | Bir hesap, bir kota satırı | `4c50e5468`, `131c8ec93`, `7c23759fe`, `d4624f00c` | ikiz okuma kuralı (tüm çiftler, 6 sa / 2 dk / 5 sn / 5 puan); tam kapılar aynı ağaçta; agent-246, agent-258, agent-224 bağımsız okuma; 26/26 görsel birebir | 0.3.83 adayı | İmzalı grubu tıklamayla yazma (makine ilkesi `quota.share_to_projects`, varsayılan kapalı) ve Claude e-posta karşılaştırması sonraki adımlar | KABUL |
| t-10168 | TUI takım haritası sıralama ve bildirim sınır testleri | `d8f60d6ef` | 5 TUI testi, mutasyon 19/60 → 60/60; 644 test, fmt/clippy/docs | 0.3.83 adayı | Yok. Sadece test | DÜŞÜK |
| t-10189 | ADR-0067 A5.4 ikinci yarı: Ayarlar'da "Cihaz ekle" QR'ı | `7f3be2927` | tam web 5523/5524 (tek hata ana dalın denetim etiketiydi, yukarıda düzeltildi), tsc, build, Docker 26/26, i18n 37, son uçta 15 test | 0.3.83 adayı | Kartta gerçek telefonla tarama beyanı yok | KABUL |
| t-10233 | Her protokol hata iletisini EN/TR denetle, ham kod gösterme | `d1cef75cc`, `21c22b839` | 240/240 kod, eksik EN 0 TR 0; 3 ham kod yolu kapandı; protokol 383, web 5522, i18n 42, şema/docs, Docker 26/26; 64 Chromium/WebKit durum EN/TR, klavye 390/1280, iki tema; GO 249 ve 224 | 0.3.83 adayı | Her sunucu hatasının çalışma anı yakalaması yok | KABUL |
| t-10293 | Markdown geçmişi iptali, arşiv indirmeleri ve bayt sınırı testleri | `227cbf46c` | 15 yeni test; mutasyon 8/31 → 31/31; tam web 5598 + 19 yeni golden; build, docs | 0.3.83 adayı | Yok. Sadece test | DÜŞÜK |
| t-10298 | Bir hesap, bir kota satırı, her yerde: TUI ve sayımlar | `e4048717a` (TUI), `b0962ab3b` (web sayıları) | Rust ve vitest aynı 18 golden örneği okuyor; TUI 635, i18n, clippy, fmt; vitest 650 dosya/5602, build, Docker 26/26 birebir | 0.3.83 adayı | Proje çipleri ve yönlendirmeler tasarım gereği makine başına | KABUL |

## Bu çizelgenin sayıları

- KABUL (29): t-6768 t-9209 t-9475 t-9491 t-9589 t-9613 t-9692 t-9709 t-9721 t-9722 t-9726 t-9745 t-9746 t-9747 t-9756 t-9762 t-9774 t-9888
  t-9913 t-10010 t-10030 t-10035 t-10062 t-10087 t-10151 t-10166 t-10189 t-10233 t-10298
- DÜŞÜK (8): t-9519 t-9591 t-9605 t-9619 t-9644 t-9653 t-10168 t-10293
- SOR (2): t-9515 t-9942

Not: t-9721, t-9722 ve t-9726 aynı commit'i (`fbc3a3ae8`) paylaşıyor; üçü birlikte kabul edilebilir.

## Maintainer'a açık sorular

1. **Web paketi boyutu (t-9515).** Hedef pencere <%90 ve gömülü <%93'tü; ulaşılan %93,6 ve %97,0 (bütçe sınırı değişmedi). Bu düzeyi kabul edelim mi, yoksa daha fazla küçültme (ör. highlight.js ya da dil dosyalarının ikiye bölünmesi) için yeni bir kart mı açalım? Önerim: kabul, ayrı bir kart açma; t-10010 gibi küçük kazançlar sürsün.
2. **Başarım denetimi (t-9942).** LCP ve Pano bütçe içinde; ama Linux ikilisi 43,26 MB (t-9975), görünür yankı ~34 ms doğrulaması (t-9976) ve fanout 59,2 fps (t-9977) takip kartlarında bekliyor. Bunlar ADR-0022 bütçesini aşıyor sayılır mı, yoksa ölçüm gürültüsü olarak mı kabul edelim? Önerim: kartı kabul et, takip kartları yürüsün.
3. **Gerçek cihaz denemeleri.** t-9692, t-10062, t-9756, t-9913 ve t-10189 gerçek telefonda/yerel Tauri penceresinde denenmedi (kartların kendi beyanı). Bunların bir kısmını sizin cihazlarınızda bir kez gözden geçirmek ister misiniz (özellikle QR'ı telefon kamerasıyla taramak)? Önerim: QR taramasını bir kez deneyin; diğerleri kabul.
4. **Bir hesap, bir kota satırı (t-10166, t-10298).** Katlama artık web'de, TUI'de ve sayımlarda gösterim olarak tamam. "Bunlar tek hesap" tıklaması şimdilik yalnızca kişinin kendi ayarına yazılıyor; imzalı kota grubuna yazmak makine ilkesi `quota.share_to_projects` (varsayılan kapalı) ister, Claude e-posta karşılaştırması da ayrı bir adım. Bu iki adımı 0.3.84'e mi alalım? Önerim: evet, ayrı kartlarla.
