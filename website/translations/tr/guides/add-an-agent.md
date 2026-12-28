# Ajan başlatma

[Agora’yı kurup açın](install.md). Kullanmak istediğiniz kodlama ajanını (Claude Code, Codex, Antigravity vb.) kendi kurulum yönergelerine göre aynı makineye kurun ve oturum açın. Agora ajanın kendi programını başlatır. Bir kodlama ajanı kurmadan denemek isterseniz aşağıda **Shell** seçeneğini kullanarak normal bir terminal açabilirsiniz.

## 1. “Ajan başlat” penceresini açın

Ana sayfada **Ajan başlat** seçeneğine basın. Bu seçeneği sol çubuktaki **Ajanlar** bölümünde de bulabilirsiniz. Listede bir proje veya makinenin yanındaki **+** düğmesi doğrudan orada ajan başlatır.

**Ajan başlat** penceresinde **Makine** alanında bilgisayarınız seçilidir. Altında **Çalışma klasörü** yer alır. `agora` komutunu bir Git çalışma kopyasında başlattıysanız bu klasör **Bilinen klasörler** altında `machine · folder` biçiminde görünür.

## 2. Klasörü seçin

**Bilinen klasörler** listesinden bir klasör seçin. İsterseniz yolu yazıp **Bu klasörü kullan** seçeneğine basın veya **Göz at** ile klasörü bulun. Dar ekranda düğme klasörün adını gösterir, örneğin **demo klasörünü kullan**. Ajan, Git çalışma kopyasındaki geçerli dalı kullanır. Ayrı bir kopya vermek için **Seçenekler → Yalıtılmış çalışma kopyası oluştur** seçeneğini kullanın.

Makine henüz bu tarayıcıya güvenmiyorsa, pencerede önce bir defaya mahsus güven tanımlamanız gerektiği açıklanır. Mesajın yanında o makinede çalıştırılacak komut ve **Kopyala** düğmesi bulunur. Açıklamanın metni sürüme göre değişebilir.
```
blackview has to trust this browser once before it starts agents from it, ... In a terminal on blackview, run this command,
check that the fingerprint it shows matches the one in Settings > Devices and trust, and answer y. Then choose the folder again:
agora node trust --from-hub
```
Eğer Agora, makinenin `PATH`'inde değilse, pencere adı verilen klasörü açın. Komutu tam olarak kopyalayın, program adı ve önekini de dahil edin, örneğin Linux veya macOS'ta `./agora` ve PowerShell'de `.\agora.exe`. Bu, Agora'nızı güvenli tutar: makine sadece güvenilen bir cihazın imzaladığı şeyi çalıştırır. Şimdi, adı (burada `blackview`) olan makinede bir terminalde bu işlemi yapın:
```
agora node trust --from-hub
```
Bu makinede henüz güvenilmeyen Agora’ya giriş yapan tarayıcıları listeler:
```
Your Agora lists a device this machine does not trust yet. Compare each fingerprint with the one the window shows in Settings > Devices and trust:
Chrome · Linux (web-927d644ffa65f886) · registered 2026-12-03 16:44 UTC
fingerprint 3056-9be6-7dda-831b-e490-dd0e
Trust these devices on this machine? [y/N]
```
Pencerede, **Ayarlar**'i açın (soldaki çubuğun altında), ardından **Cihazlar ve güven**'ün altında **Siz**. **Ad ve parmak izi**, bu tarayıcının `3056-9be6-7dda-831b-e490-dd0e` gibi **Parmak izi**'sini gösterir. Aynıysa, `y` yazın ve Enter'a basın. `Trusted Chrome · Linux (...) on this machine.`'i görüyorsunuz

**Ana sayfa**'e dön, tekrar **Ajan başlat**'yi seç ve klasörü seç. Her makine tarayıcı başına bir kez sorar. Başka bir cihazınıza zaten güveniliyorsa, **Başka bir cihazdan onay iste** o cihazın bu tarayıcıyı onaylamasına izin verir. Daha sonra katılan bir makine sırasında sorar `agora join` (bkz. [Bir makine ekle](add-a-machine.md)).

Eğer **Ajanlar → Bir proje ekle** seçeneğinden başladıysanız, klasör altındaki mesajda **Cihazlar ve güven** seçeneğini seçin. Bu, iletişim kutusunu kapatır ve ayarları açar. Seçtiğiniz makinede yukarıdaki güven adımlarını izleyin. Aynı pencerede yeniden **Ajanlar → Bir proje ekle**'ye döndüğünüzde klasörü kontrol edin. **Bu klasörü kullan** seçeneğini seçin, ardından **Projeyi ekle**'yi tıklayın. Şimdi bu yerde bir ajan başlatabilirsiniz.

## 3. Ajanı seçip başlatın

**Ajan** altında, bu makine başlatabilecek ajanları görürsünüz:

- **Kurulu**: programları bu makinede çalışır. **Terminal** türleri kendi kendi üzerinde olduğu gibi bir terminalde çalışır; **Sohbet** türleri Agora ile yapılandırılmış bir şekilde konuşur.
- **Agora'da henüz denenmedi**: Bu makinede çalıştırılan programı olan, ancak Agora ile test edilmeyen genel ajan listesinden gelen ajanlar.
- **Kurulu değil** bölümünde makinenin programını bulamadığı yerleşik ajanlar görünür. Programı o makineye kurduğunuzda ajan **Kurulu** bölümüne geçer. Diğer ajanları **Ayarlar → Ajanlar** altındaki herkese açık listede bulabilirsiniz.

Düz bir terminal için birini veya **Shell** altındaki **Başlat**'i seçin. **İzinler** yalnızca bunları atlamak için bir yol sunan ajanlar için görünür. Orada **İzin istesin** varsayılandır (ajan bir şeyleri değiştirmeden önce size sorar). **Başlat**'i seçin.

Pencere, ajanı kendi bir sekmesinde açar: adı (örneğin `shell · amber`), durumu (**Boşta**, **Çalışıyor**, **Sizi bekliyor**), makine, klasör ve dal, ve ajanın terminali ya da chat'ı. **Ajanlar** (sol taraftaki çubukta) projesindeki bir listede yer alır; **Makine** bu listeden yukarıda, ajanları makineye göre gruplar. **Ana sayfa** üzerinde kendi kartı vardır.

## İlk mesaj

Bir sohbet ajanı için bir istek yazın ve **Gönder**'i seçin. Bir terminalde, önce herhangi bir giriş veya kurulumu bitirin. Kaydedilen bir istekle başlamak için komut paletini açın ve **Yardımcı başlat**'yi seçin. Ön ayarın **Ayarlar**'ü için **Yardımcılar** → **İlk mesaj**'yi kontrol edin. Pencere terminalin alamayacağını söylüyorsa, hazır olduğunda kendiniz yazın.

Pencereyi açık tutun. Birkaç saniye sonra ajan panosunda ve kendisine ait sayfada bekleyen bir mesaj görünür. Pencere, ajanın hazır olmasına kadar en fazla beş dakika bekler. Eğer metin "gönderilmemiş" olarak görünürse, önce terminal veya chat'i kontrol edin. **Yeniden gönder** çalışan bir ajan üzerinde isteği yeniden denetir. **Bu kopyayı kaldır** metni pencereden kaldırır. Gönderim belirsizse ya da giriş kutusunda zaten metnin bir kısmı olabilirse, o zaman önce oraya bakın ve herhangi bir metin yazmadan önce kontrol edin. Bu durumda pencere yeniden deneme sunmaz. Hâlâ gereken metni kopyaladıktan sonra pencere yeniden yüklenir veya kapatılır.

Bir ajan, istek olmadan açılabileceği gibi, proje liderinin doğrudan yazdığı durumda da başlayabilir. `agora manual mesh`'e bakın, iki dakikalık sessizlik süresi ve koşulları öğrenin.

## Ajan çalışırken

- Ajan, sizi (bir soru, bir onay) beklerken **Sizi bekliyor** gösterir ve sağ taraftaki **Sizi bekliyor** panosunda görünür.
- **Ana sayfaya dön** tüm ajanlarınıza döner; ajan hâlâ çalışıyor kalır.
- Agora makinede yeniden başlatılırsa veya güncellenirse, çalışan bir ajan hâlâ durumunu bildirirken, onun koruyucusu (yanıtı ajanı yeniden başlatma sürecinde devam ettiren küçük program) bu sürümüne veya daha yeni bir sürümse, ajanın durumu korunur; koruyucu sadece bir ajan çalışırken değiştirilir. Diğer herhangi bir ajan, ekranından okunan durumunu gösterir ve tekrar başlatılana kadar bu durumu korur: ajanın kendi bildirdiği durum ve bu bildirim gerektiren her şey, son başlangıçta geri döner.
- Bir ajanı sonlandırmak için, ajanının menüsünde **Ajanı kapat** seçeneğini seçin (`...` işareti ile **Ajanlar** bölümünde ya da **Ana sayfa** bölümündeki kartına sağ tıklayarak). "Fake-acp · sky'yi kapatın. Bu ajanı sonlandırır. …" mesajı görüntülenir ve **Çalışmaya devam etsin** ve **Ajanı kapat** seçenekleri sunulur. Konuşma, kapatılan listede kalır.
- Bir terminaldeki ajanın son cevabını kopyalamak istiyorsanız, aynı menüde **Son yanıtı kopyala** seçeneğini seçin: önce tam cevabı görürsünüz ve **Kopyala** seçeneği, cevabı panoya koyar. Bu, makinenin cevaplarını okuyabildiği ajanlara (şu anda WrongStack için) uygulanır.
- Bu makinedeki bir terminalden aynısı mümkündür: `agora agent start KIND --cwd FOLDER`, `agora agent list`, `agora agent stop AGENT_ID` (`agora agent kinds`, bu makinenin başlatabileceği türleri listeler).

## Kesintiden sonra sürdürme veya yeniden başlatma

**Sürdür** seçeneğini seçerek kaydedilmiş bir konuşma devam ettirin. Ajan, oturum kimliği sağlamazsa, aynı klasörde yeni bir konuşma başlatmak için **Yeniden başlat** seçeneğini seçin. Her iki durumda da Agora, o ajanı başlatırken açıkça seçtiğiniz izin modunu korur. Eğer kaydedilmiş bir konuşma var ve yerine yeni bir konuşma başlatmak isterseniz, yeni başlangıç için normal izinler uygulanır.

Pencerede ajanı kontrol edin. **Sormadan çalışıyor** demek, onay beklemadan hareket edebilmesi anlamına gelir. Eğer şimdi istemektedirse, kilidi göstererek nedenini görelim. Makine onay gerektirebilir, sahibi yeniden kurulumu kapatmış olabilir ya da ajan, kaydedilen seçeneği artık sunmamış olabilir.

Makine sahibi, makinede çalışan ajanın çalıştığı yerde `~/.agora/data/policy` dosyasında `resume.restore_permissions = false` olarak yeniden başlatma işlemini kapatabilir. PowerShell'de [ayarlar klasörünü bulun](install.md#find-your-settings-in-powershell) ve `Join-Path $agoraHome 'data\policy'` komutunu kullanın. Eğer hizmet `--data DIR` parametresiyle çalışıyorsa, bu klasör içindeki `policy` dosyası kullanılır. Politika ve varsayılan değerleri geri almak için `agora manual files`'e bakın.

## Çalışan bir terminal ajanının konuşmasını okuma

Ajanı açın ve **Konuşma**'nin yanında **Terminal**'i seçin. Ajan, görünümleri değiştirirken çalışmaya devam eder. Okuyabileceğiniz şey, aracın ne kaydettiğine bağlıdır.

- Eğer araç bir konuşma sunuyorsa, sorular ve cevaplar gelince okunabilir. Konuşmada **Geçmiş**'i kullanarak daha önceki alışverişe erişebilirsiniz.
- Eğer **Terminal geçmişi** görünüyorsa, **Terminalde bul**'yı kullanarak makine tarafından saklanan satırları arayın. **Daha eski** ya da **Daha yeni** seçeneğini kullanarak eşleşmeleri sayfalamak için geçiş yapın. **Terminal geçmişini yenile** komutu yeni bir görüntü alır. Daha önceki çıktı eksik olabilir ve tam ekran aracı hiçbir satır bırakmayabilir. Bu görünüm sadece okunabilir.

**Terminal** seçildiğinde canlı çıkışa döner ve çalışan aracı doğrudan yazabilirsiniz.

Bağlantı kesildikten sonra, terminal mevcut ekranı tekrar gösterir. Yerleşim kaybı olup olmadığını görmek için **Bağlantı Yeniden Kuruldu** satırına yukarı kaydırın. Tam ekran araçları yerine kısa bir bildirim gösterir. Makinenin hâlâ tuttuğu son satırları istemek için sayfayı yeniden yükle. Yeniden yükleme bu pencerenin geçmişiyle değiştirir; korumak istediğin daha eski satırları önce kopyalayın.

## Mesaj yazma ve arama

Bir mesaj kutusu mevcutsa, uzun bir istek ve karakter sayısı için **Geniş düzenleyici** seçin. Yeni bir satır oluşturmak için Shift+Enter tuşlarına basın. Metin hazır olduğunda Enter tuşuna basılıp ya da **Gönder** seçeneğine tıklayın.

Eski bir cevabı bulmak için konuşmaya yukarıya kaydırın. **Daha önceki mesajları göster**, zaten yüklü mesajları gösterir. Eğer **Önceki mesajları yükle** seçeneği görünürse, makineden daha eski mesajları almak için bunu kullanın. Sonra **Geçmiş**, **Sorularda ve yanıtlarda arayın** yazın ve **Önceki mesaj** ya da **Sonraki mesaj** butonlarını kullanın. Tarih, açıldığında yüklü mesajları arar. Daha fazla mesaj yüklenen sonra, kapatıp yeniden açın. Terminal menüsündeki ayrı **Geçmiş** eylemi Git commit'lerini gösterir.

**Context** , ajayın bildirdiği anda ne kadar kontekst penceresinin kullanıldığını gösterir. **Kullanım**'ı açın ve **Plan limitleri** altında ajayın bildirdiği sınırları kontrol edin. Sınırlar görünmüyor ise, bu, kullanımın bitmiş olmamasını göstermez. Antigravity için, terminal ve chat sürümleri her ikisi de `agy usage --json` dosyasından plan sınırlarını okur.

## Claude Code terminalinde konuşmalar arasında geçiş

Linux, macOS ve Windows'ta, ana interaktif Claude Code terminalini kullanarak konu değiştirin. `/resume` yazıp aynı proje klasöründe ve hesapta bulunan bir önceki konuyu seçin veya `/clear` yazarak yeni bir konu başlatın. Makine değişikliği doğruladıktan sonra **Sürdür** ve yeniden başlatma, sadece açtığınız konuya döner. Bir alt ajan ya da tek seferlik komut bu seçimde değişiklik yapamaz.

Eğer makine değişikliği doğrulayamazsa ya da başka bir ajan zaten o konuşmayı açmışsa, kaydedilen seçim aynı kalır. "Adı farklı bir konuşma olan bir rapor" görürseniz, **Ajan başlat** seçeneğini seçin ve **Önceki oturum** altındaki **Başlat** seçeneğine tıklayarak konuşmayı kendi seçebilirsiniz.

Windows'ta makine, yeni konuşmanın kaydedilmesi önce ana terminalin kurulan oturum hook'unu çalıştırdığını da doğrular.

## Ajanları çalıştıkları makineden yönetme

### Yeni ajanlar için hesap seçme

Bu makinede bulunan hesapları görmek için `agora node account list` komutunu çalıştırın. Ajanın ayrı hesaplar desteklediğini göstermesi durumunda, KIND'ı ajan türü ile ve LABEL'ı kendi seçtiğiniz kısa isimle değiştirin.

1. `agora node account add KIND LABEL` komutunu çalıştırın ve yazdığı ID'yi kopyalayın.
2. `agora node account login ID` komutunu çalıştırın ve sağlayıcının girişini tamamlayın. `agora node account status ID` ile kontrol edin.
3. `agora node account use KIND ID` komutunu çalıştırarak, bu makinede o tür için gelecekteki başlangıçlar için seçin. Çalışan ajanlar hesaplarını korur. `agora node account use KIND default` komutunu kullanarak normal ayarlara dönmek için kullanın.

Bir pencerede terminalde yazma işlemi için onay gerekli mi olduğunu kontrol etmek için `agora node typing status` komutunu çalıştırın. Saklı gizli bilgiyi çıkarmak için isimleri `agora node secret list` ile kontrol edin ve sadece istediginizini `agora node secret remove NAME` ile kaldırın. Gizli bilgiyi ayrı ayrı sağlayıcısıyla iptal edin.

### Kullanılabilir ajanların listesini yönetme

Eğer kendi agent paket listenizi tutuyorsanız, `agora agent source add FILE` komutunu bu JSON dosyasıyla çalıştırmadan önce listede bulunan programları ve kaynakları inceleyin. Bu, bu makinenin hangi paketleri sunacağını değiştirir.

Kayıt defterinden kurulan adaptörler için `agora adapter list` komutunu çalıştırarak ismini bulun. Bir adaptör için güncelleme kontrol etmek için `agora adapter update NAME` komutunu, ya da o adaptörü kaldırmak için `agora adapter remove NAME` komutunu kullanın.

### Görevden sonra disk alanı açma

`agora workspaces` komutunu çalıştırarak ayrı ayrı çalışma klasörlerinin boyutunu ve durumunu görebilirsiniz. Temizleme işlemini önceden görüntülemek için `agora workspaces clean --dry-run` komutunu kullanın. Yolları kontrol ettikten sonra, uygun klasörleri silmek için `agora workspaces clean` komutunu çalıştırın. Kendiniz seçtiğiniz klasörler korunur.

### Kısıtlı bir ajan başlatılamıyorsa

`agora doctor` ile başlayın. Etkilenen makinede sadece belirlediği düzeltmeyi uygulayın.

- **Ubuntu** — Eğer AppArmor kullanıcı alanlarını engellerse, bir yönetici `sudo agora confinement enable-namespaces` komutunu kurulan uygulama için kullanabilir. Bu, bu yola bir profille donatır. Bu profili kaldırmak için `sudo agora confinement disable-namespaces` komutunu kullanın.
- **Windows** — Kısıtlama varsayılan olarak devre dışıdır. Etkinleştirilmişse ve proje klasörünün gerekli etiketini alamaması durumunda, `agora confinement prepare-folder PATH` komutu klasörün izinlerini ve altındaki tüm izinleri değiştirir. Her zaman ayrı bir proje klasörü kullanın, tam bir disk ya da paylaşılan klasör kullanmayın. Önerilen değişiklikleri önce inceleyin. `agora confinement prepare-folder PATH --undo` komutu ile hazırlama işlemi geri alınır.

## Sorun giderme

| Gördün mü? | Yap |
| --- | --- |
| İstediğiniz ajan **Kurulu değil** altındadır | O makinede programını kurun ve orada giriş yapın. Eğer kurduysanız ve hâlâ eksikse, makinenin Agora'sı bir `PATH`'de bulunmayan yerden (giriş hizmeti, SSH oturumu) başlatılmış olabilir: o makinede `agora doctor` komutunu çalıştırın, bu komut hangi yere baktığını söyler; sonra o program çalıştığı bir terminalde `agora down` ve `agora` komutlarını çalıştırın. |
| "... bu tarayıcıyı bir kez güvenmek zorunda ..." tekrar, güvenmesinizden sonra | Farklı bir tarayıcıya ya da cihaza güvenildi. **Ayarlar** > **Cihazlar ve güven** bölümünde parmak izini karşılaştırın ve `agora node trust --from-hub` komutunu yeniden çalıştırın |
| `No device is registered on your Agora yet.` | Bu tarayıcıda önce pencereye giriş yapın, sonra `agora node trust --from-hub` komutunu yeniden çalıştırın |
| `Every device registered on your Agora is already trusted on this machine.` | Bu tarayıcı güvenilir; yeniden klasör seçin. Eger pencere hâlâ soruyorsa, yeniden yükleyin |
| `Nothing was trusted: this is not an interactive terminal.` | Bir terminalde girerek çalıştırın, betikten veya pipeden değil |
| Rolünüz bu klasörü seçmek için izin vermez. Sahip ile konuşun. | Bir ekip üyesi olarak giriş yaptınız; sahip size projeleri verir ([Ekip olarak çalışın](team.md)) |
| Yeni bir Codex ajanı **Sizi bekliyor**'yi aynı anda gösteriyor, terminalinde "Hooks'un gözden geçirilmesi gerekiyor" | Agora, ajanın durumunu belirten hook'ları verir; her biri Agora’nın kendi programını `agent report` olarak çalıştırır. Codex, her makinede bir kez sormakta (ve Agora başka bir klasöre geçtikten sonra tekrar) ve bu durumda onu onaylar. **İncele hook'larını** seçerek bunları görürsünüz ve onaylırsınız. **Tümünü onayla ve devam et** seçeneği, senin yeni oluşturduğun herhangi başka hook'ı da onaylar. Eğer **Onaylamadan devam et** seçeneğini yaparsan, ajan önceki gibi çalışır ve Agora durumunu ekranından okur. |
| Ajan başlar ve giriş yapmadığını söyler | O makinede ajanın kendisine giriş yapın (kendine ait giriş komutu), sonra tekrar başlatın |
| Pencereden paylaşılan bir araç (gizli bir başlık ile bir web adresi) her mesajı cevaplar ancak birini cevaplamaz | Ajandan o araca gönderilen bir mesaj, yalnızca satır sonu işaretinin dahil olduğu tüm satır en fazla 4 MiB (4,194,304 bayt) olduğunda ve geçerli metin olduğunda iletilir. Agora, daha uzun bir satırı veya metin olmayan bir satırı sonuna kadar atlar ve bir sonraki satırı okur: araç sona ermez ve sunucu asla yarım mesaj almaz. Ajandan bir mesajda daha az göndermesini isteyin (örneğin içeriği yerine bir dosyanın yolu). |
| Bir chat ajanının onay kartında **İzin ver** var ancak **Hep izin ver** yoktur, ancak ajan cevapları hatırlamak istiyor | O ajanın o cevaba ait kendi adı (seçenek kimliği) 4.096 byte'ı aşıyor, bu nedenle Agora bunu sunmuyor: bir cevap, ajan tarafından gönderildiği gibi kimlik ile imzalanır ve kimlik asla kesilmez. Hâlâ bir kez onaylayabilirsiniz. |
| Bir chat ajanının onay kartı, kısaltılmış bir başlık ya da kısaltılmış "Kendi kelimeleriyle" etiketi gösterir | Agora, kart oluşturulmadan önce başlık ve etiketin ilk 4.096 baytını saklar (bir karakter kesilmez), bu yüzden kart ve imzalanan metin kısaltılmıştır. Başlık altındaki detay, 300 bayt sonra kesilir ve “…” ile biter. |
| "Ajan, açık bir şekilde Agora tarafından sunulabilecek bir cevap olmadan '…' istemiştir, bu nedenle reddedilmiştir." | Ajanın isteği, yukarıda belirtilen bir kez cevap veya her zaman cevap sunmamıştır, bu nedenle sizin bir seçiminiz yoktu: Agora’nın sizin adına "hayır" cevabı vermiş ve işlem çalışmamıştır. |
| Her şeyi yaptım mı? | `agora doctor` makinede ajan çalıştığı yerde |
