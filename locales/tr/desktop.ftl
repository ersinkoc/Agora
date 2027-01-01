# Masaüstü uygulamasının kendi kelimeleri (apps/desktop): menüsü, bildirimleri ve bağlanma ekranı (t-11056). Hub'ın sayfasının
# kendisininkiler web.ftl'dedir.

desktop-menu-help = Yardım
desktop-menu-safe-mode = Güvenli kipte aç
desktop-menu-settings = Ayarlar…
desktop-menu-view = Görünüm
desktop-menu-zoom-in = Yakınlaştır
desktop-menu-zoom-out = Uzaklaştır
desktop-menu-actual-size = Gerçek boyut
desktop-menu-manual = Kılavuz
desktop-menu-release-notes = Sürüm notları

desktop-menu-about = { $app } hakkında
desktop-menu-services = Servisler
desktop-menu-hide = { $app } uygulamasını gizle
desktop-menu-hide-others = Diğerlerini gizle
desktop-menu-show-all = Tümünü göster
desktop-menu-quit = { $app } uygulamasından çık
desktop-menu-file = Dosya
desktop-menu-close-pane = Bölmeyi kapat
desktop-menu-reopen-tab = Kapatılan sekmeyi yeniden aç
desktop-menu-close-window = Pencereyi kapat
desktop-menu-edit = Düzen
desktop-menu-undo = Geri al
desktop-menu-redo = Yinele
desktop-menu-cut = Kes
desktop-menu-copy = Kopyala
desktop-menu-paste = Yapıştır
desktop-menu-select-all = Tümünü seç
desktop-menu-full-screen = Tam ekranı aç/kapat
desktop-menu-window = Pencere
desktop-menu-minimize = Küçült
desktop-menu-maximize = Pencereyi büyüt
desktop-menu-bring-all-to-front = Tümünü öne getir

desktop-start-busy = { $app } penceresini açamadı: az önce kapatılan bir { $app } penceresi verilerini hâlâ tutuyor. Birkaç saniye bekleyip uygulamayı yeniden açın.
desktop-start-failed = { $app } başlatılamadı. Uygulamayı yeniden açmayı deneyin.

desktop-notify-finished-named = { $name } işini bitirdi.
desktop-notify-needs-you-named = { $name } sizi bekliyor.
desktop-notify-finished =
    { $count ->
        [one] Bir ajan işini bitirdi.
       *[other] { $count } ajan işini bitirdi.
    }
desktop-notify-needs-you =
    { $count ->
        [one] Bir ajan sizi bekliyor.
       *[other] { $count } ajan sizi bekliyor.
    }

# Yerel akış izni (ADR-0178)
desktop-flow-title = Akış izni
desktop-flow-intro = Akışların bu makinede neler yapabileceğini seçin.
desktop-flow-off = Kapalı
desktop-flow-give = Ajanlara görev atayabilir
desktop-flow-give_and_check = Ajanlara görev atayabilir ve denetim çalıştırabilir
desktop-flow-off_help = Bu makine akışlardan yeni iş almaz. Çalışan denetimler durur. Henüz ajanlara iletilmemiş görevler görev listesine döner. Ajanlar aldıkları işleri sürdürür. Akışı hemen durdurmak için görev listesinde Durdur’u seçin.
desktop-flow-give_help = Bu makinedeki ajanlar görev alabilir. Denetimler kapalı kalır.
desktop-flow-give_and_check_help = Akışlar ajanın çalışma klasöründe komut da çalıştırabilir.
desktop-flow-last_confirmed = Kaydın tamamlandığı doğrulanamadı. Son doğrulanan izin
desktop-flow-save = İzni kaydet
desktop-flow-saved = Kaydedildi. Makine yeni izni bildirdiğinde Makineler sayfası güncellenir.
desktop-flow-changed = Pencere açıkken ayar değişti. Pencereyi kapatıp yeniden açın.
desktop-flow-failed = Yerel izin okunamadı veya kaydedilemedi. Makinenin bağlı ve Agora'nın güncel olduğunu kontrol edin.

# Bağlanma ekranı (apps/desktop/ui/shell.js, t-11056): pencerenin kendi kelimeleri, pencerenin arayüz söz dağarcığında — "hub" iç
# kelimedir, ekran Agora'nızdan söz eder. Parmak izi, hub'ın kaydının adlandırdığı gibi sertifika parmak izi (web.ftl); komutlar
# literaller olarak kalır, çünkü pencere var olmadan önce o sayı ve sertifika dosyasının geldiği tek yer orasıdır.
desktop-connect-title = Agora'nıza bağlan
desktop-connect-intro = Agora'nızın adresini girin ve sertifikasını alın.
desktop-connect-address = Agora'nızın adresi
desktop-connect-ca = CA sertifikası
desktop-connect-discover = Bu adresten al
desktop-connect-discovering = Agora'nızın sertifikası okunuyor…
desktop-connect-ca-help = Yukarıdaki adresten alın ya da Agora'nın çalıştığı makinede agora hub ca komutunu çalıştırıp çıktısını yapıştırın. Dosyanın yerini agora hub ca path söyler.
desktop-connect-compare-fetched = Bu parmak izini Agora'nın çalıştığı makinede “agora hub fingerprint” komutunun yazdırdığı sertifika parmak iziyle karşılaştırın.
desktop-connect-confirm-fetched = Parmak izleri eşleşiyor
desktop-connect-certificate-changed = Bu sertifika, bu adres için gösterilen veya kaydedilen sertifikadan farklı. Bağlanmadan önce yeni parmak izini karşılaştırın.
desktop-connect-address-error = Agora'nızın adresini bağlantı noktasıyla birlikte girin. Örnek adres hub.example.com:7443.
desktop-connect-certificate-unavailable = Bu adresten kullanılabilir bir sertifika alınamadı. Adresi kontrol edin veya Agora'nın çalıştığı makineden sertifikayı yapıştırın.
desktop-connect-confirm = Bu sertifika parmak izinin Agora'nın çalıştığı makinede “agora hub fingerprint” komutunun yazdırdığıyla aynı olduğunu kontrol edin, sonra bağlanın.
desktop-connect-connect = Bağlan
desktop-connect-failed = Bağlanılamadı. Adresi ve sertifikayı kontrol edin.
desktop-connect-badca = Bu adresin sertifikasını alın ya da yapıştırın ve bağlanmadan önce parmak izini kontrol edin.
desktop-connect-unreachable = Agora'nız yanıt vermedi. Adresi kontrol edin ve Agora'nın çalıştığından emin olun.
desktop-connect-kept-off = macOS bu uygulamayı yerel ağınızdan uzak tuttu. Agora'nız çalışıyorsa Sistem Ayarları > Gizlilik ve Güvenlik > Yerel Ağ'da bu uygulamayı açın, sonra yeniden deneyin.
desktop-connect-untrusted = Bağlantı doğrulanamadı. Adresi kontrol edin ve sertifikanın parmak izini, Agora'nın çalıştığı makinede agora hub fingerprint komutunun yazdığıyla karşılaştırın.
desktop-connect-asked = “agora desktop” bunu bu makinedeki Agora'nız için doldurdu. Parmak izini onun yazdırdığıyla karşılaştırın, sonra bağlanın.
desktop-connect-askedca = “agora desktop” komutunun verdiği dosya, en fazla 64 KB'lık bir sertifika olarak okunamadı. Agora'nızın ca.pem dosyasını buraya yapıştırın.
desktop-connect-askedother = “agora desktop” başka bir Agora istedi: { $hub }. Yukarıdaki adres ve sertifika, bu uygulamanın daha önce bağlandığı Agora'nın.
desktop-connect-useother = Bunun yerine { $hub } kullan
desktop-connect-askedca2 = “agora desktop” bu Agora'yı başka bir sertifikayla istedi. Yukarıdaki sertifika, bu uygulamanın daha önce güvendiği sertifika.
desktop-connect-useca = Bunun yerine bu sertifikayı kullan
desktop-connect-busy-fallback = Yerel adres kullanımda olduğu için uygulama bu kez Agora'nızı başka bir adreste açtı. Yeniden oturum açmanız gerekecek.
desktop-connect-cancel = Vazgeç
desktop-connect-edit = Düzenle
desktop-connect-cut = Kes
desktop-connect-copy = Kopyala
desktop-connect-paste = Yapıştır
desktop-connect-select-all = Tümünü seç
