# Pano incelemesi · 18 Aralık 2026

**Önce t-6716 ve t-7230'u kabul için değerlendirin.** Uzman rolleri için ikinci kez geliştirme işi açmadan önce eski
adımları yeni kartlarla eşleştirin. [Tek sayfalık karar listesi](2026-12-18-board-decisions.md) 59 kartı kapsıyor.
Kartların durumunu değiştirmedim.

## Sayım

17 Aralık'ta dört ayrı `task_list` sorgusundan kaydedilen 277 farklı kimlik ve `main` üzerindeki `834b822e4` esas alındı.
Sorgular tek bir işlem içinde yapılmadı. Liderin önceki sayımına göre açık kart sayısı 125'ten 124'e, üstlenilenler 4'ten
6'ya değişti. İncelemede 106, tamamlanan 41 kart var. 18 Aralık, istenen rapor başlığı ve dosya tarihidir.

- 124 açık kartın 59'u `human` veya `decision` etiketli. Bunların 23'ünde kayıtlı yanıt, 30'unda doğrulama işi,
  altısında öneri var. Bir kararın kayda girmesi, uygulamanın bittiğini göstermez.
- 40 kartın listede görünen ve tamamlanmamış en az bir doğrudan bağımlılığı var. t-6687'nin iki bağımlılığı da
  listede yok. Bu kartı da ayrı tutunca 41 kartın ilerlemesi kontrol gerektiriyor. Yedisi aynı zamanda etiketli.
  Böylece 124 − 59 − 41 + 7 = **31** kartta bu iki işaretten hiçbiri yok. Bunların bazılarında gerçek cihaz veya ADR gereği var.
- Python ile her açık kartın `depends_on` alanından tamamlanmış kimlikler çıkarıldı. Kalan bağlantılar bağımlılığı olmayan
  bir karta veya bulunamayan bir kimliğe kadar izlendi. Aynı köke birden fazla yoldan ulaşan kart bir kez sayıldı.
  Aşağıdaki kökler örtüşür. Uygulamanın gerçekten hangi karta izin verdiği sınanmadı.

## Kapanış ve birleştirme önerileri

Commit kimlikleri `main` geçmişinden. Kart başlığı, açıklaması ve varsa bitiş koşulu ilgili commit ve inceleme kaydıyla
karşılaştırıldı. Deneyler bu incelemede yeniden çalıştırılmadı.

| Kart | Öneri | Kanıt ve kalan kontrol |
| --- | --- | --- |
| t-6716 | Tamamlandı olarak sunun | `ea391f20c` kurulu sürümle 13/13 ve 10/10, `9e50c8b41` güncelleme sonrası başlatma deneyini ve takip kaydının kapanmasını belgeliyor. [İki sonuç](2026-12-17-t6716-root-step-runs.md) aynı dosyada. |
| t-7230 | Karar kartını kapatın | `23bc7235a` iki şema adımının kapsamını açıkça kaydediyor. Uygulama testleri kendi kartlarında kalmalı. |
| t-6758 | Test kanıtına kadar tutun | `a9c834801` özelliği ve testleri içeriyor, iki gerçek pencereyle uçtan uca deneyi kapsamıyor. `a56408e4c` seçeneği başlangıçta boş bırakıyor. Eski “varsayılan işaretli” ölçütünü güncelleyin. |
| t-6760, t-6761, t-6754 | Ana kartı tutun | `2ec5f5d20`, `7cd213980`, `ceae2855c`, `e55a418f5` Tailscale adımlarını karşılıyor. Mac'te gerçek ağ deneyi ve A4 Cloudflare formu ayrı kanıt istiyor. t-6680 kılavuz kontrolü bu deneyin yerine geçmez. |
| t-7227, t-7229 | Eski sürüm taleplerini ayırın | `b79446dcb` v0.3.76 etiketinin hedefi. Dört makinenin aynı anda o sürümde olduğu doğrulanmadı. `9e50c8b41` gmktec'nin 0.3.83'e geçtiğini gösteriyor. 0.3.75 kurulumunu tekrarlamayın. |
| t-6966, t-7228 | Tek inceleme listesinde birleştirin | 0.3.72 döneminin 53 kartı ile güncel 106 kart aynı küme değil. Aşağıdaki üç çizelge karar hazırlığıdır. Kabul ve iade kişide kalır. |
| t-6967 | Üç platform raporuna bağlayın | macOS `ede53ba0c` (t-6646 tamamlandı), Linux `0a9886da8` ve Windows `105bf56e0` (t-6645 ve t-6647 incelemede). Sürümler 0.3.78 ve 0.3.79. Atlanan adımları ayrıca izleyin. |
| t-6627 | Sahibine sorun | İstenen üç metin dosyası bu çalışma klasöründe bulunamadı. Yerel deneme çıktıları için Git geçmişi tek başına yeterli değil. |
| t-10311 | Tutun | `0d8af25f0` yaklaşık 100 ms'lik aralığı açıkça sonraya bırakıyor. Mevcut yeniden başlatma testi bu aralığın kapandığını göstermiyor. |
| t-8317 | Kalan adımları ayırın | `6577f679d`, `3f6f01168`, `9a55ad70c` güncelleyicinin parçalarını, `9e50c8b41` gerçek kurulumu gösteriyor. Sahip penceresindeki durum adımını ayrıca doğrulayın. |
| t-6655, t-6671, t-6678 | Uygulama ve deneyleri ayırın | `35d638c47`, `9018366df`, `270ebdb9f` bağlantı işlemlerini kapsıyor. `461025c04` Linux kanıtı. [Masaüstü testlerinde](../ux/plugins.md) macOS ve Windows bağlantı deneyleri bekliyor. |
| t-6723, t-6707, t-6636 | Tutun | `04019dbd3` ve `cb9083b12` Windows kodunu, `f30b056dc` yalnız ilk kota adımını gösteriyor. `124413224` kontrol listesi değişikliği. Gerçek oturum ölçümlerini isteyin. |
| t-6658, t-6668 | Kapsamı daraltın | `323bb8582` ile [ADR-0188](../adr/0188-agora-wing-the-product-name-and-the-wing.md) kabul edildi. Ad ve alan adı belli. Logo ve marka kontrolü ayrı, geçiş işi t-10321–t-10328 altında. |
| t-6649, t-6740, t-6735 | Aynı ölçüm oturumunu kullanın | WAN ölçümü t-6740'ta, doğrudan yol kararı t-6649'da kalsın. Önizleme için t-6735'in kendi ölçütünü koruyun. |
| t-9976, t-9977 | Birlikte ölçün, ayrı sonuç verin | [Performans incelemesi](2026-12-17-perf-audit.md) sonrasında fiziksel ekranda tuş gecikmesi ve kare hızı farklı kabul ölçütleri. |

### Uzman rolleri

t-7148 iki ADR'yi kapsıyor. `ffb5fcaa0` taşıma biçimini ekledi. Aşağıdaki eşleşmelerde eski kartı yeni çalışmaya bağlayın.
Adım numaraları tek başına yeterli değil. Özellikle 8 ve 9'un iş dağılımı değişti.

| Eski kart | Karşılık ve öneri |
| --- | --- |
| t-7756, t-7757 | 02 ve 03 için t-8305 `ba4efb707`, t-8400 `e4ce46439`. İkinci commit eski kartların kişi kabulünü beklediğini belirtiyor. |
| t-7758, t-7759 | 04 ve 05 için t-8420 `f791aaaca`, t-8639 `67a026e76`. Yerel kayıt ve iletim kanıtlarını eski kartlara bağlayın. |
| t-7760, t-7761 | 06 ve 07 için t-8682 `340af4e42`, t-8753 `72ebd273d`. Ortak ve yerel adımların kabulünü birlikte inceleyin. |
| t-7762, t-7763 | Kontroller `c4cb5e3fc`, görev teslimi `9f9b1aca8`, `83aeeec4e`, `9a4fe948d`, `5f9793038`. Kuyrukta değişen atamayı ve geciken sonucu ayrı doğrulayın. |
| t-7764 | Durdurma iki tarafta da var (`00999d31b`, `78baa9b39`). Yeniden yükleme koşulunu kontrol edin. |
| t-7765, t-7766 | t-9228 `089644677` ve t-9229 `0c8b71d20` ile birleştirin. |
| t-7767, t-9195, t-9321 | Kabul deneyini t-9195'te toplayın. `03c340f38` [deney planı](2026-12-16-specialist-acceptance.md), `821795126` taslak düzeltmesi. İki makinedeki deney sonuçları ve t-9321'in iki pencereli doğrulaması gerekli. |
| t-7768, t-9230 | Tek etkinleştirme kartı tutun. Önce t-9195'in sonucunu isteyin. t-7148 kapanmadan ADR-0186 kapsamını ayrıca kontrol edin. |

### İncelemede kalan kartlar

[İlk çizelge](2026-12-16-review-sheet.md) (`4740c6af7`), [ikinci](2026-12-17-review-sheet.md) (`30c472de2`) ve
[üçüncü](2026-12-17-review-sheet-3.md) (`fbfd3dd5a`) içinde geçen kimliklerle 17 Aralık dökümündeki 106 kartı karşılaştırınca dört kimlik
hiç geçmiyor. t-6652 (`c8dd17b1f`), t-10299 (`a8814713c`), t-10306 (`5817ea9e3`) ve t-10319 (`323bb8582`)
sonraki çizelgeye aday. Bir kimliğin metinde geçmesi kabul edildiği anlamına gelmez.

## Engellerin kaynağı

Listede görünen 16 kökten yalnız t-10321 üstlenilmiş. Diğer satırlarda önerilen sorumlu yazıyor.
Numaralar kartların `t-` sonrasındaki bölümüdür. Sağ sütun dolaylı bağımlılıkları da içerir.

| Kök | Sorumlu ve sonraki iş | Etkilenen kartlar |
| --- | --- | --- |
| 6638 | Proje sahibi ve platform ekipleri devralma provasını planlasın. | 6639 |
| 6641 | Hesap sahibi araç başına klasör seçimini doğrulasın. | 6790 |
| 6655 | macOS ve Windows ekipleri t-6678 sonuçlarını eklesin. P5 için yeni bir ek adı seçin. | 6685, 6686 |
| 6656 | Kullanıcı gerçek oturum kontrolünü tamamlasın. | 6741 |
| 6658 | Ürün sahibi logo ve marka kontrolünü ayırsın. | 6668 |
| 6659 | Yayın sorumlusu SignPath başvurusunu doğrulasın. | 6662, 6666 |
| 6660 | Yayın sorumlusu Apple imza hazırlığını doğrulasın. | 6664, 6666 |
| 6669 | Pano sorumlusu bağlantıyı denetlesin. İmzalı kurulum kılavuzu ile eklenti bağlantı testi farklı işler. | 6671 |
| 6688 | Katalog sahibi depoları ve yayın düzenini doğrulasın. | 6695 |
| 6708 | Kullanıcı zamanlı ekran kayıtlarını planlasın. | 6709, 6711 |
| 6722 | Kullanıcı ilk araç grubunu seçsin. | 6729, 6730, 6731, 6732, 6738, 6739 |
| 6758 | Web ekibi iki pencere deneyini ve yeni varsayılanı belgeleyip kabul istesin. | 6760, 6761 |
| 7756 | Lider yukarıdaki eşleşmeleri ve kabul kayıtlarını denetlesin. | 7757–7768 |
| 10321 | **agent-249** S1 yöntemini `6e8fe2f6a` ile karşılaştırsın. | 10324, 10325 |
| 10322 | Yayın ekibi kurulu güncelleyicinin yönlendirme testini kaydetsin. | 10326, 10328 |
| 10323 | Proje sahibi önce [ADR-0189](../adr/0189-a-repository-transfer-keeps-its-projects.md) önerisini değerlendirsin. | 10327 |

**Eksik yedi kimlik.** Durum sorgularında ve ayrı ayrı kimlik sorgularında sonuç alınamadı. Bu durum tamamlanma kanıtı
değil. Pano sorumlusu arşivi ve bağımlılık bağlarını kontrol etsin.

| Kökler ve ilgili kayıt | Etkilenen kartlar |
| --- | --- |
| 6653 (`6f047e351`), 6674 (`7be42876e`) | 6687 doğrudan, 6689 ve 6696 dolaylı. 6696 her iki köke doğrudan da bağlı. |
| 6661 (`8d404b44c`), 6665 (`a76033cbb`), 6675 (`f8cd2abec`), 6677 ([39. karar](../backlog/decisions.md)), 6684 (`ed12a5146`) | 6696 |

**Grafikte görünmeyen koşullar.** ADR-0188 depo taşıma için hem proje kimliği hem yönlendirme doğrulaması istiyor.
t-10327 yalnız t-10323'e bağlı. t-10322 sonucunu da arayın. t-10326 ve t-10328 üzerindeki t-10322 bağlantısını
aşama sırasıyla karşılaştırın. t-9230'a t-9195 kabulünü, t-6669'a imza doğrulamasını bağlamayı değerlendirin.
t-6741 ve t-6636 gibi gerçek hesap işi olan kartlarda kişi katkısını açıkça işaretleyin.

Diğer serbest kartlarda kapanış önerisi yok. t-6015 için önce ADR, t-6630 ve t-6631 için platform desteği,
t-6703 ve t-9932 için Windows kanıtı, t-10295 için 195 CSS piksel genişlikte yeniden test gerekiyor.
