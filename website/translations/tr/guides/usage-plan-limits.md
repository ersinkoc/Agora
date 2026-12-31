# Kullanım ekranında plan sınırlarını görüntüleme

**Kullanım** bölümü, Claude Code, Codex ve Antigravity planlarınızın ne kadarını kullandığınızı gösterir. Böylece bugün hangi ajanların çalışmaya devam edebileceğini görebilirsiniz. Bu rehber, kartlardaki bilgileri ve birden fazla makinede aynı hesapla oturum açtığınızda ne olduğunu açıklar.

## Nereye bakmalısınız?

- **Uygulama penceresinde** gezinme çubuğundan **Kullanım** bölümünü veya sağ paneldeki **Kullanım** sekmesini açın. Telefonda **Diğer → Kullanım** yolunu izleyin.
- **Terminal istemcisinde** `agora tui` içindeki Kullanım paneli aynı ölçümleri gösterir.

**Tüm planlar** bölümünün başındaki **Sınıra en yakın plan**, çevrimiçi planlar arasında kullanım yüzdesi en yüksek olanı, ilgili dönemi ve sıfırlanma zamanını gösterir. Güncel ölçümü olmayan planlar bu özete girmez. **En çok token kullanan ajan** tüm projelerdeki ajanları, her birinin başlatıldığından beri bildirdiği token sayısına göre karşılaştırır.

Plan kartında iç halka beş saati, dış halka yedi günü kapsar. Çubuklarda aracın bildirdiği diğer dönemler de yer alır. Her çubuğun yanındaki kullanım yüzdesini ve sıfırlanma zamanını kontrol edin. %80’den itibaren uyarı rengi kehribardır. Kırmızı, hakkın tükendiği anlamına gelir. Eksik veya eski ölçümler ayrıca işaretlenir.

## Birden çok makinede tek hesap

Plan sağlayıcıdaki hesabınıza bağlıdır. Eskiden üç makinede aynı Claude, Codex veya Antigravity hesabıyla oturum açarsanız üç özdeş kart görürdünüz. Artık ölçümleri uyuştuğu sürece bu makineler **tek kartta** birleştirilir.

- Kartta **Aynı hesabı kullanan makineler** başlığıyla makine adlarını görürsünüz.
- **Bu makineler aynı plan sınırlarını bildirdiği için tek hesap olarak gösteriliyor.** açıklaması yer alır.
- **Makineye göre kullanım** seçeneği her makinenin ölçümünü kartın altında ayrı ayrı gösterir.

**Ölçümler ne zaman uyuşur?** Agora hangi hesapla oturum açtığınıza bakmaz. Birleştirme için e-posta adresi, belirteç veya oturum dosyası kullanmaz. Yalnızca makinelerin zaten bildirdiği ölçümleri karşılaştırır. Hesapları ayırt edebilmek için ölçümün son altı saatte yapılmış olması ve bir miktar kullanım göstermesi gerekir. Hiç kullanılmamış bir planda dönem her ölçümle ileri kayar. Bu nedenle böyle bir plan hiçbir zaman birleştirilmez.

Her iki makinenin de bildirdiği bir dönem için sıfırlanma zamanları arasında en fazla beş saniye fark olabilir. İki ölçüm arasında en fazla iki dakika varsa kullanım yüzdeleri de en fazla beş puan farklı olabilir. Tek bir dönemin uyuşmaması bile makinelerin ayrı gösterilmesine yol açar. En az bir dönem uyuşmalıdır. Bir karttaki her makinenin ölçümü diğer tüm makinelerle uyuşmalıdır. Bu otomatik eşleştirme kaydedilmez. Ölçümler uyuşmadığında kart yeniden ayrılır.

## Tahmin hatalı olduğunda

- **Bunlar tek hesap** seçeneği, ölçümler farklı olsa bile kartı bir arada tutar. O anki ölçümler farklıysa kartta **Plan sınırları şu anda farklı.** yazar. Kart yine de ayrılmaz.
- **Aynı hesap değil** seçeneği, ölçümleri uyuşsa bile iki makineyi ayrı tutar. Kartta **Şunlardan ayrı tutuyorsunuz** ifadesinin yanında ilgili makinelerin adları görünür. **Yeniden birleştirmeye izin ver** bu tercihi geri alır.
- Birleştirilmiş karttaki bir makinenin ölçümleri artık uyuşmuyorsa **Plan sınırları artık eşleşmiyor** ifadesinin yanında makinenin adı görünür. Makine yeniden kendi kartında gösterilir.

İki tercih de kullanıcı hesabınıza kaydedilir ve diğer cihazlarınıza aktarılır.

## Birleştirme neleri değiştirmez?

- Yalnızca Kullanım ekranındaki gösterim değişir. Sınırlar, yönlendirmeler ve görevler aynı kalır.
- Adını kendiniz belirlediğiniz bir gruba eklenen makine ikinci kez birleştirilmez.
- Ajanlar tek makinede çalıştığı için ajan etiketleri ve ajan başlatma ipucu makine bazında çalışmaya devam eder.
- Projenin plan etiketleri ve yönlendirmeleri her makineyi ayrı sayar. Uyarı sayısı, durum çubuğu ve telefondaki plan bilgisi ise birleştirilmiş kartları sayar.
- Terminal istemcisi de ölçümleri uyuşan makineleri aynı şekilde birleştirir ve kartın altında **Aynı hesap: Bu makineler aynı sınırları bildiriyor.** yazar. Burada **Bunlar tek hesap** ve **Aynı hesap değil** düğmeleri yoktur. Kararı yalnızca ölçümler belirler.
