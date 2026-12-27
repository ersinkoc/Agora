# Akış denemesi: adım adım (Türkçe)

Bu sayfa, panodaki **akışı** (şablon: "Geliştir, test et, incele") ilk kez güvenle denemek için yazıldı. Akış, **Sıradaki** sütunundaki
bir kartı alır, geliştirici ajana verir, testleri çalıştırır, sonra inceleyici ajana verir ve sizin onayınızı bekler.
Ne olduğunu ve neden bu sırayla denendiğini `docs/reviews/2026-12-13-flow-dogfood.md` ("First trial") anlatır.

**Projeler** bölümünde projenizi seçin. **Ekip** sekmesinde **Geliştirici** ve **İnceleyen** rollerine çalışan iki ayrı
ajan atayın. Şablon incelemeden sonra kararınızı bekler. Paylaşılan görev listesinde inceleme kapalıysa **Proje ayarları**
sekmesinde **İncelemeyi aç** düğmesine basıp değişikliği onaylayın.

Denetim, kartı o sırada tutan ajanın makinesinde çalışır. Bu şablon kartı inceleyene vermeden önce denetlediği için
geliştiricinin makinesinde
**Görev alır ve denetim çalıştırır** (`give_and_check`) gerekir. İnceleyici ayrı bir makinedeyse o makine için **Görev alır**
(`give`) yeterlidir.

**Makineler** bölümünden makineyi seçin. Geçerli izni **İzinler → Akış izni** altında görebilirsiniz. İlgili makinede masaüstü uygulamasını açıp
**İzni değiştir…** seçeneğini kullanın ve yerel pencerede **İzni kaydet** düğmesine basın. Tarayıcıda veya başka bir
makinenin panelinde gösterilen terminal komutunu ilgili makinede çalıştırın. Komut eski sürümde bulunmuyorsa aynı panelde
gösterilen yerel politika dosyasını düzenleyin. Ayrıntılar için [Akış izni rehberine](flow-permission.md) bakın.

## On adım

1. **Denemelik tek bir kart hazırlayın.** **Görevler** sekmesinde küçük, yalnızca belge değiştiren bir kart açın (**Görev ekle**). Kartı açıp **Etiketler**
   alanına tek satır olarak `flow` yazın, **Değişiklikleri kaydet** deyin. Başka hiçbir karta `flow` etiketi koymayın. Kartı henüz
   **Sıradaki** sütununa taşımayın.
2. **Akış sayfasını açın.** Aynı projenin **Akış** sekmesine geçin. Akış yoksa sayfada "Henüz akış yok" yazar.
3. Kurulum için geniş bir pencere kullanın. Telefonda akışı izleyebilir ve durdurabilirsiniz, ancak kuramazsınız.
   **Akış kur…** düğmesine basın. **Akış kur** penceresinde **Geliştir, test et, incele** seçili gelir. Bu pencere yalnızca
   proje sahibinde ve cihaz anahtarı olan pencerede görünür.
4. **Adımlar** listesinin ilk satırına tıklayın. **Hangi kartlar** alanında `flow` yazmalı ve altında
   "Yalnızca bu etiketi taşıyan Sıradaki kartları alınır." görünmelidir. Alan boşsa her kartın alınacağını bildiren kırmızı bir uyarı çıkar. O durumda
   **başlamayın**. Alana `flow` yazıp Enter'a basın. Dördüncü satırdaki denetim komutunu da kontrol edin.
   Şablon `cargo test` çalıştırır. Projeniz farklı bir komut kullanıyorsa bu satırı açıp komutu değiştirin ve Enter'a basın.
5. **Sınırlar** bölümünde **Görevler** 3 olmalı (varsayılan). Deneme için 1 yapmanız daha da güvenlidir.
   **Süre** varsayılan olarak 4 saattir. Deneme için 1 ya da 2 saat seçin.
6. **Hangi işi kim yapar** bölümünde geliştirici ve inceleyici için çalışan birer ajan seçili olmalı. Biri "çalışmıyor" diyorsa
   **Başlat** ya da **Başkasını seç** ile düzeltin; **Akışı başlat** düğmesi ikisi de çalışmadan açılmaz. İnceleyici, işi yapan
   ajan olmamalı.
7. **İzin sormadan çalışan ajanlar.** Bir ajanın altında kırmızıyla "Bu ajan sormadan çalışıyor: ona görev vermek reddedilir…" yazıyorsa
   ya başka bir ajan seçin ya da pencerenin altındaki **İzin sormadan çalışan ajanlara da görev verebilsin** kutusunu kendiniz
   işaretleyin (bunu yalnızca o ajana güveniyorsanız yapın; kutu kapalıyken akış onları atlar ve verme reddedilir).
8. **Akışı başlat**'a basın. Açılan **“lead-dev-review” akışı imzalanıp başlatılsın mı?** ekranı henüz hiçbir şey başlatmadı; şunları
   okuyun: **Görev alımı** satırı "1. adım: Sıradaki, “flow” etiketli" demeli ("tüm etiketler" ya da kırmızı uyarı varsa **Vazgeç**); **Görevler**
   sayısı beklediğiniz olmalı; ajanların listesi ve izin kutusunun durumu doğru olmalı. Doğruysa **İmzala ve başlat**.
9. **Şimdi kartı Sıradaki sütununa taşıyın** ve Akış sayfasını izleyin: **Akıştaki görevler** altında kartın adımı ve kimde olduğu
   görünür. Geliştirici raporunu gönderince kart **İnceleme** sütununa geçer. Bu sırada testler ve inceleme henüz bitmemiş olabilir.
   Testler geçerse akış inceleyiciye ayrı bir görev verir. Akışın **İncelemeni bekliyor** demesini bekleyin.
   Test sonucunu ve inceleyicinin raporunu okuyun. Her şey yolundaysa kartı kabul edin.
10. **Durdurmak için:** Akış sayfasında **Akışı durdur** (ya da panonun üstündeki akış çubuğunda **Durdur**) → açılan pencerede onaylayın.
    Çalışan denetim durur. Henüz ajana ulaşmamış görevler geri alınır. Ajana ulaşmış işler onda kalır. Bir kart ters giderse yalnızca o kart için
    **Bu görev için durdur** da vardır. Şüphe ettiğiniz an durdurun: akış sonradan yeniden kurulabilir.
    Yalnızca bir kartı durdurduysanız akışın onu yeniden alabilmesi için kartı Sıradaki’ye taşıyın.

## Bir şey ters giderse

- **Beklenmedik bir kart alındıysa:** hemen **Akışı durdur**. Alınan kartlar Engellenen'e taşınmış olabilir; etiketi ve sütunu elle düzeltin.
- **"Reddedildi" (ör. verme reddedildi):** çoğu zaman 7. adımdaki izin kutusu ya da makinenin akış ayarıdır; ayar değiştiyse birkaç saniye
  içinde duyurulur, olmadıysa makineyi bildirin.
- **Hiçbir şey olmuyor:** kartın gerçekten **Sıradaki** sütununda ve `flow` etiketli olduğunu, iki ajanın çalıştığını ve akışın
  "Çalışıyor" durumunda olduğunu kontrol edin.
- **Ajan çalışıyor ama kartı almıyor:** Akış, plan sınırına ulaştığı bilinen ajanı atlar. Aynı işi yapabilecek başka bir ajan olup olmadığını kontrol edin.
- **Akış durakladıysa** önce **Duraklama nedeni** satırını okuyun. Denetimin sonucu kaybolduysa aynı akışı yeniden başlatmak denetimi tekrar çalıştırır. Önce dosyaları kontrol edin.
- **Akış kartı engellediyse** sorunu giderip kartta **Akışa geri ver**’e basın. Kart **Sıradaki**’ye döner. Yalnızca etiketi değiştirmek yetmez.
- **Süreyi değiştirmek için** aynı akışı yeni bitiş saatiyle yeniden başlatın. Bekleyen görevler ve çalışan denetim de yeni bitiş saatine uyar. Durdurulmuş bir denetim kaldığı yerden sürmez.
