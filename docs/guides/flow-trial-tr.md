# Akış denemesi: adım adım (Türkçe)

Bu sayfa, panodaki **akışı** (şablon: "Lider, geliştir, incele") ilk kez güvenle denemek için yazıldı. Akış, **Sıradaki** sütunundaki
bir kartı alır, geliştirici ajana verir, testleri çalıştırır, sonra inceleyici ajana verir ve sizin onayınızı bekler. Sürüm 0.3.73 ve
sonrası için. Ne olduğunu ve neden bu sırayla denendiğini `docs/reviews/2026-12-13-flow-dogfood.md` ("First trial") anlatır.

Başlamadan önce **Takım** sayfasında çalışan bir **geliştirici** ve bir **inceleyici** seçin. Denetim adımı, kartı o sırada
tutan ajanın makinesinde çalışır. Bu şablon, kartı inceleyiciye vermeden önce denetlediği için geliştiricinin makinesinde
**Görev alır ve denetim çalıştırır** (`give_and_check`) gerekir. İnceleyici ayrı bir makinedeyse o makine için **Görev alır**
(`give`) yeterlidir.

Geçerli izni **Makineler → Yönet → Akış izni** altında görebilirsiniz. İlgili makinede masaüstü uygulamasını açıp
**İzni değiştir…** seçeneğini kullanın ve yerel pencerede **İzni kaydet** düğmesine basın. Tarayıcıda veya başka bir
makinenin panelinde gösterilen terminal komutunu ilgili makinede çalıştırın. Komut eski sürümde bulunmuyorsa aynı panelde
gösterilen yerel politika dosyasını düzenleyin. Ayrıntılar için [Akış izni rehberine](flow-permission.md) bakın.

## On adım

1. **Denemelik tek bir kart hazırlayın.** Panoda küçük, yalnızca belge değiştiren bir kart açın (**Görev ekle**). Kartı açıp **Etiketler**
   alanına tek satır olarak `flow` yazın, **Değişiklikleri kaydet** deyin. Başka hiçbir karta `flow` etiketi koymayın. Kartı henüz
   **Sıradaki** sütununa taşımayın.
2. **Akış sayfasını açın.** Sol listede **Proje** grubundaki **Akış** satırına tıklayın. Akış yoksa sayfada "Henüz akış yok" yazar.
3. **Akış kur…** düğmesine basın. Pencerenin adı **Akış kur**; kaynak olarak **Lider, geliştir, incele** seçili gelir. Bu pencere yalnızca
   proje sahibinde ve cihaz anahtarı olan pencerede görünür.
4. **Hangi kartlar** alanına bakın. İlk adımda (**Adımlar** listesinde 1. satır) `flow` yazmalı ve altında "Yalnızca bu etiketi taşıyan
   Sıradaki kartlar alınır." görünmelidir. Alan boşsa kırmızı bir uyarı çıkar: "“Sıradaki” sütunundaki HER kartı … alır". O durumda
   **başlamayın**: alana `flow` yazıp Enter'a basın.
5. **Sınırlar** bölümünde **Görevler** 3 olmalı (varsayılan). Deneme için 1 yapmanız daha da güvenlidir. Süreyi (**Süre**) 1 ya da 2 saat bırakın.
6. **Hangi işi kim yapar** bölümünde geliştirici ve inceleyici için çalışan birer ajan seçili olmalı. Biri "çalışmıyor" diyorsa
   **Başlat** ya da **Başkasını seç** ile düzeltin; **Akışı başlat** düğmesi ikisi de çalışmadan açılmaz. İnceleyici, işi yapan
   ajan olmamalı.
7. **İzin sormadan çalışan ajanlar.** Bir ajanın altında kırmızıyla "Bu ajan sormadan çalışıyor: ona görev vermek reddedilir…" yazıyorsa
   ya başka bir ajan seçin ya da pencerenin altındaki **İzin sormadan çalışan ajanlara da görev verebilsin** kutusunu kendiniz
   işaretleyin (bunu yalnızca o ajana güveniyorsanız yapın; kutu kapalıyken akış onları atlar ve verme reddedilir).
8. **Akışı başlat**'a basın. Açılan **“lead-dev-review” akışı imzalanıp başlatılsın mı?** ekranı henüz hiçbir şey başlatmadı; şunları
   okuyun: **Görev alımı** satırı "Sıradaki, “flow” etiketli" demeli ("tüm etiketler" ya da kırmızı uyarı varsa **Vazgeç**); **Görevler**
   sayısı beklediğiniz olmalı; ajanların listesi ve izin kutusunun durumu doğru olmalı. Doğruysa **İmzala ve başlat**.
9. **Şimdi kartı Sıradaki sütununa taşıyın** ve Akış sayfasını izleyin: **Akıştaki görevler** altında kartın adımı ve kimde olduğu
   görünür; geliştirici işini bildirince test çalışır, sonra inceleyiciye gider, sonunda sizden onay bekler (kart İnceleme'ye düşer).
   Her şey yolundaysa kartı kabul edin.
10. **Durdurmak için:** Akış sayfasında **Akışı durdur** (ya da panonun üstündeki akış çubuğunda **Durdur**) → açılan pencerede onaylayın.
    Yeni adım başlamaz, çalışan denetim sona erer; verilmiş işler ajanlarında kalır. Bir kart ters giderse yalnızca o kart için
    **Bu görev için durdur** da vardır. Şüphe ettiğiniz an durdurun: akış sonradan yeniden kurulabilir.

## Bir şey ters giderse

- **Beklenmedik bir kart alındıysa:** hemen **Akışı durdur**. Alınan kartlar Engellenen'e taşınmış olabilir; etiketi ve sütunu elle düzeltin.
- **"Reddedildi" (ör. verme reddedildi):** çoğu zaman 7. adımdaki izin kutusu ya da makinenin akış ayarıdır; ayar değiştiyse birkaç saniye
  içinde duyurulur, olmadıysa makineyi bildirin.
- **Hiçbir şey olmuyor:** kartın gerçekten **Sıradaki** sütununda ve `flow` etiketli olduğunu, iki ajanın çalıştığını ve akışın
  "Çalışıyor" durumunda olduğunu kontrol edin.
