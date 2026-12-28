# Makinenin akışa katılmasına izin verme

[Görev panosu kılavuzunda](../manual/board.md) anlatılan akış, bir projenin görevlerini ajanlar arasında aktarır. Proje sahibi akışı kurar ve imzalar. Her makinenin sahibi de kendi makinesinin akıştan hangi işleri alabileceğini belirler. Bu rehber ikinci kararı, yani makinenin **Akış izni** ayarını açıklar. İzin verilmemiş bir makine akıştan hiçbir iş almaz. Akışın içeriği bu kuralı değiştiremez, Agora’nın hub’ı da izni genişletemez.

## Üç izin seçeneği

| Penceredeki seçenek | Makinenin davranışı |
| --- | --- |
| **Kapalı** | Makinedeki ajanlar akıştan görev almaz. Başka bir seçenek belirlenene kadar bu ayar geçerlidir. |
| **Görev alır** | Akış, bu makinedeki ajanlara görev verebilir. Akışın denetimleri burada çalıştırılmaz. |
| **Görev alır ve denetim çalıştırır** | Akış hem görev verebilir hem de bu makinede denetim çalıştırabilir. Denetim, belirli bir klasörde yürütülen bir komuttur. Projenin testlerini çalıştırmak buna örnektir. |

Bu üç seçeneğin makinedeki terminalde karşılıkları sırasıyla `off`, `give` ve `give_and_check` değerleridir.

Denetim, o adımda görevi elinde tutan ajanın makinesindeki proje klasöründe çalışır. Örneğin akış geliştiricinin işini inceleyiciye devretmeden önce denetliyorsa geliştiricinin makinesine **Görev alır ve denetim çalıştırır** izni gerekir. İnceleyici görevi alacak ve akışın sonraki adımlarında denetim çalıştırmayacaksa onun makinesinde **Görev alır** yeterlidir.

### Kapalı seçeneği ne yapar?

Makine akıştan yeni iş almaz. Ajana iletilmeyi bekleyen görev panoya döner. Paylaşılan panoda değişiklik, hub makineden haber aldığında görünür. Talimatları daha önce alan ajan çalışmaya devam eder. Eski sürüm kullanan makineler kuyruktaki talimatları yine de iletebilir.

İzin yaklaşık beş saniye boyunca kapalı kalırsa bu makinede çalışan denetim durur ve ilgili akış duraklar. Bu kural hem yerel hem de paylaşılan panolarda geçerlidir. Makinenin kendi panosundaki akış da bir sonraki adımda duraklar. Paylaşılan panodaki akış diğer makineleri kullanmayı sürdürebilir. **Görev alır ve denetim çalıştırır** yerine **Görev alır** seçerseniz burada çalışan denetim hemen durur.

Akışı hemen durdurmak için panodaki **Durdur** seçeneğini kullanın. İzin kapalı olduğu için duraklayan bir akışı sürdürmek üzere, izin geri verildikten sonra sahibinin aynı akışı yeniden kurması gerekir.

## 1. Makinedeki izinleri görüntüleyin

**Makineler** bölümünden makineyi seçin, **İzinler** sekmesini açın ve **Akış izni** ayarını bulun. İznin nasıl değiştirileceğini yalnızca makine sahibi görür. Başlığın yanındaki küçük etiket hangi seçeneğin geçerli olduğunu gösterir. **Durum bilinmiyor** ifadesi makinenin şu an bağlı olmadığı ve Agora’nın geçerli ayarı bilmediği anlamına gelir.

## 2. İzni değiştirin

İki yöntem vardır. İkincisi, yalnızca SSH üzerinden erişebildiğiniz makinelerde de çalışır.

- **Makinenin kendi masaüstü uygulamasından.** **İzni değiştir…** düğmesi yalnızca o bilgisayardaki masaüstü uygulamasında görünür. Uygulama, makine adını değil kendi katılım kaydını denetler. Ayrı bir yerel pencere açılır. Bu pencerede makinenin adı ile **Kapalı**, **Ajanlara görev ver** ve **Ajanlara görev ver ve denetim çalıştır** seçeneklerinin etkileri açıklanır. Birini seçip **İzni kaydet** düğmesine basın. Onayı o makinenin başındaki kişi vermelidir. Tarayıcı, eklenti veya başka bir bilgisayardaki pencere bu izni değiştiremez. Ayar pencere açıkken değişmişse pencereyi kapatıp yeniden açmanız istenir.
- **O makinedeki terminalden.** **Terminal komutları** bölümünde komutların hangi makinede çalıştırılacağı belirtilir. **İzni değiştir…** düğmesi de görünüyorsa önce bu bölümü genişletin. Her komutun yanında bir **Kopyala** düğmesi vardır.

  ```
  agora node flow off
  agora node flow give
  agora node flow give_and_check
  ```

  İstediğiniz komutu o makinede Agora’yı çalıştıran kullanıcı olarak yürütün. Geçerli ayarı `agora node flow status` ile görebilirsiniz. Özel bir veri klasörü kullanıyorsanız başlatırken verdiğiniz `--data DIR` seçeneğini ekleyin. Komutların altında politika dosyasının yolu görünür. Varsayılan konum `~/.agora/data/policy` dosyasıdır. Windows’ta yol `%USERPROFILE%\.agora\data\policy` konumundan farklıysa [ayar klasörünü kontrol edin](install.md#find-your-settings-in-powershell). Dosyaya elle `flow = give` veya `flow = give_and_check` satırını ekleyebilir ya da var olan `flow` satırını değiştirebilirsiniz. Tanınmayan değerlerde izin kapalı kalır ve Agora satırı anlayamadığını bildirir.

Her iki yöntemde de yeni seçim pencereye hemen yansımaz. Makine yeniden bağlanıp ayarı bildirdiğinde görünür. Ayrıca [Akış izni](../manual/files.md#flow-permission) bölümüne bakın.

## 3. Aynı adı taşıyan iki makineyi ayırt edin

İki makinenin adı aynı olsa bile Agora bunları kimliklerinden ayırt eder.

- **Akış kurarken** ve akışı imzalamadan önceki onay ekranında “Geliştirici, akış işinin kapalı olduğu Sunucu makinesinde çalışıyor” gibi bir uyarı görebilirsiniz. Uyarı, ilgili rolü üstlenen ajanın çalıştığı makinenin kimliğine dayanır. Adı “Sunucu” olan iki makineden yalnızca biri akışa izin veriyorsa uyarıyı ancak ajan izin vermeyen makinede çalıştığında görürsünüz.
- Makineleri ayırt etmek için makinenin **Ayarlar** sekmesinden **Yeniden adlandır…** seçeneğini kullanın. Kimlik, ajanlar, roller, geçmiş ve izinler değişmez. Ayrıca **Makine kimliğini kopyala** ile kimliği makinedeki değerle karşılaştırabilirsiniz. Her satırın hangi makineyi anlattığını kolayca görmek için bunu akışı kurmadan önce yapın.

## Sorun giderme

| Gördüğünüz durum | Yapılacak işlem |
| --- | --- |
| **Durum bilinmiyor** | Makine bağlı değil. Başlatıp yeniden bakın. |
| Kurulumda ilgili makinede akış işlerinin veya denetimlerin kapalı olduğu uyarısı var | Makineye **Görev alır** veya **Görev alır ve denetim çalıştırır** izni verin. Pencere yeni seçimi gördüğünde uyarı kaybolur. |
| Masaüstü uygulaması kaydı doğrulayamadı | Düğmenin altındaki son doğrulanan izni kontrol edin. Tekrar deneyebilmeniz için yeni seçiminiz korunur. Dosya başka bir yerde değiştiyse önce pencereyi yeniden açın. |
| Kaydettiğiniz seçim görünmüyor | Makinenin yeniden bağlanıp ayarını bildirmesini bekleyin veya makinede `agora node flow status` komutunu çalıştırın. |
| Çalışan akışı hemen durdurmanız gerekiyor | Panodan durdurun. Terminal istemcisinde `x` seçili kartın çalışmasını, `X` tüm akışı durdurur. İkisi de önce onay ister. [Pano kılavuzuna](../manual/board.md) bakın. |
| Ajan çalışıyor ama görev almıyor | Akış, plan sınırına ulaştığı bilinen ajanı atlar. Aynı rolü başka bir ajanın üstlenip üstlenemeyeceğini kontrol edin. Makine iznini değiştirmek plan sınırını sıfırlamaz. |
| Akış durakladı | **Duraklama nedeni** satırını okuyun. Denetimin sonucu kaybolduysa aynı akışı başlatmadan önce etkilerini inceleyin. Denetim tekrar çalışacaktır. |
| Akış bir kartı engelledi | Sorunu giderin ve kartta **Akışa geri ver** seçeneğini kullanın. Kart **Sıradaki** sütununa döner. Yalnızca etiketi değiştirmek yeterli değildir. |

Akışı durdurmak, bekleyen atamaları iptal eder ve çalışan denetimleri sonlandırır. Daha önce teslim edilen işler ajanda kalır. İş sürerken sahibi aynı akışı farklı bir bitiş saatiyle yeniden başlatırsa bekleyen atamalar ve çalışan denetimler yeni bitiş saatine uyar. Durdur komutuyla iptal edilen işler yeniden başlamaz.
