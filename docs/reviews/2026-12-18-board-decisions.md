# Pano kararları · 18 Aralık 2026

**59 kart, 59 yeni soru anlamına gelmiyor.** 17 Aralık'taki [pano dökümünde](2026-12-18-board-audit.md) insan veya karar etiketi taşıyan açık kartlar aşağıda.
**K** [karar kaydında](../backlog/decisions.md) yanıtı var. **Ö** öneri, **D** doğrulama veya kişi katkısı gerekiyor.
Okun sağında yanıtın hangi işi ilerleteceği yer alıyor. Önce t-6722 için araçları, t-6708 için kayıt zamanını ve t-6638 için prova tarihini seçmenizi öneriyorum.

| Hesaplar, ajanlar ve çalışma düzeni | Kurulum, platformlar ve dağıtım |
| --- | --- |
| **D t-6722** Deneme hesapları için ilk araç grubunu seçin → altı entegrasyon kartı. | **D t-6637** İki platformun imza işlerini alt kartlardan izleyin → imzalı sürüm. |
| **D t-6721** Önceliği kullanılan araçlara verin → ilk terminal tanımları. | **D t-6659** SignPath başvuru durumunu doğrulayın → Windows imzası. |
| **D t-6739** 40 ACP türünü gruplar hâlinde sınayın → doğrulanmış katalog. | **D t-6660** Apple üyeliğini ve imzalama hazırlığını doğrulayın → macOS paketi. |
| **D t-6654** Eksik ekran örneklerini ayrı hesaplarla tamamlayın → durum testleri. | **D t-6666** Aynı imzalı sürümü iki sistemde açın → dağıtım onayı. |
| **D t-6656** Gerçek oturumlarda görev, başlık ve başlangıcı sınayın → t-6741. | **K t-6644** Önizleme kanalı önce, Homebrew imzadan sonra → yayın sırası. |
| **D t-6708** Claude Code ve Codex geçişlerini zamanlayın → t-6709 ve t-6711. | **Ö t-6658** Adı ve alan adını koruyun, logo ile marka kontrolünü ayırın → t-6668. |
| **D t-6641** Her araçta iki hesapla klasör seçimini sınayın → terminalde hesap seçimi. | **K t-6650** Sürüme bağlı statik kılavuz seçildi → Yardım bağlantısı. |
| **D t-6643** ACP oturum açma akışlarını kişiyle sınayın → araç başına destek bilgisi. | **D t-6673** İlk kurulumu yeni kullanıcılarla ölçün → beş dakika hedefi. |
| **D t-6706** ACP ve MCP süreç zincirini sistem bazında ölçün → eksik platform kanıtları. | **D t-6648** LAN, SSH ve eski cihaz için zaman ayırın → RM-05, RM-07, RM-08. |
| **D t-6700** Paylaşılan beceriyi ve MCP sunucusunu dört araçta deneyin → M8.4. | **D t-6632** İki kişiyle LAN oturumu planlayın → ekip kullanım testi. |
| **Ö t-6698** Güncel agy sürümünde oturuma özel beceri desteğini doğrulayın → yöntem seçimi. | **D t-6638** Gidiş dönüş devralma provasını planlayın → t-6639. |
| **K t-6794** Sağlayıcı kimliğini bekleyin, eş okumaları ayrı tutun → ADR-0165 ertelenir. | **D t-6679** Telefon ve gerçek bağlantıyla uzaktan erişimi sınayın → M4.5. |
| **K t-6787** Varsayılan giriş değişince yeni kota kaydı başlatın → hesap ayrımı. | **K t-7230** İki kapsam da kayıtlı → t-6758 ve t-6760 için tekrar onay gerekmez. |
| **K t-6705** Reddedilen atamayı yalnızca sahibine bildirin → ekip bildirimi. | **D t-7229** 0.3.75 isteğini güncel gmktec kaydıyla karşılaştırın → eski talep kapanabilir. |
| **D t-6687** İki makinede lider, geliştirici ve inceleyici akışını deneyin → t-6689. | **D t-6716** [İki deneyi](2026-12-17-t6716-root-step-runs.md) kabul için sunun → tekrar kurulum gerekmez. |
| **K t-6689** Önce gerçek deneme, gerekirse zamanlayıcı → sonraki akış türü. | **K t-6726** Kurulum sonrası yeniden başlatmayı doğrulayın → güncelleme bildirimi kararı. |
| **D t-7228** Güncel İnceleme sütunundan kabul veya iade seçin → bağlı kartlar. | **K t-6783** Eski bağlantı sürümlerinin bırakılacağı sürümü belirtin → Unix geçişi. |
| **D t-6719** Gerçek GitHub makbuzlarını doğrulayın → kayıt saklama kararı. | **K t-6791** Linux kapsamını koruyun, adlandırılmış hedefleri çıkarın → ADR-0047. |
| **D t-6688** Katalog depoları ve yayın sorumlusunu belirleyin → t-6695. | **K t-6744** Mevcut taramayı koruyun → Windows varsayılanı öncesi izin incelemesi. |
| **Ö t-6695** Üç dış yazar olana kadar yeni katmanı erteleyin → katalog politikası. | **K t-6725** Aynı kullanıcı altında bellek sınırını belgeleyin → ek ölçümün kapsamı. |
| **D t-6655** Eksik macOS ve Windows bağlantı deneylerini tamamlayın → P5. | **K t-6724** Kısıtlama durumunu ve nedenini gösterin → cihaz bilgisi. |
| **Ö t-6685** P4 sonrası salt okunur olayları ayrı bir ekte tanımlayın → P5 kararı. | **K t-6727** Ayrışan kayıtları sahibinin ayırmasını sağlayın → yeniden eşitleme. |
| **Ö t-6686** P5 sonrası somut talebi bekleyin → otomasyon kapsamı. | **K t-6737** İptal edilen belirteç için geçmişi yeniden yazmayın → kayıt bütünlüğü. |
| **K t-6728** Kısa işaretin tam adını koruyun → erişilebilir durum satırı. | **K t-6633** Ölçülen eşiğe kadar SQLite ile kalın → ikinci depo ertelenir. |
| **K t-6697** Bölme stilini temada tutun → ayrı ayar gerekmez. | **K t-6773** Yeni dil bağlarını tüketici çıkınca üretin → tek aktarım biçimi. |
| **D t-6670** Türkçe metinleri ana dilde gözden geçirin → resmî hitap tutarlılığı. | **K t-6713** Şimdilik sorgulamayı koruyun → olay akışı için önce ADR. |
| **D t-6734** Telefonda 5 ve 12 makineyle kare süresini ölçün → Office bütçesi. | **K t-6720** Önce görüntü yükünü ölçün → terminal grafikleri kararı. |
| **D t-6717** Üç masaüstünde gerçek tıklamaları sınayın → yerel görünüm sorunları. | **Ö t-8862** Yalnızca eksik satırları alın, boşlukları belirtin → ADR-0100 kararı. |
| **D t-6853** Üç sistemde Yapıştır tablosunu tamamlayın → pano uyumluluğu. | **K t-6764** Yalnızca derleme çıktılarını temizlemeyi önerin → başlangıç penceresi. |
| **K t-6693** Tüm cihazlardan silme ve gönderen etiketi seçildi → ADR-0164. | |
