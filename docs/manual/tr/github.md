# Projelerde GitHub

**Projeler** bölümünü açın, projeyi seçin ve **GitHub** sekmesine geçin. Burada açık pull request ve issue’ları, GitHub bağlantılarını,
taslakları, kontrol sonuçlarını ve son başarılı kontrolü görebilirsiniz. Sayının yanındaki `+` listede başka sonuçlar da olduğunu belirtir.
GitHub’a veya izleyen makineye ulaşılamadığında son başarılı sonuç durumuyla birlikte görünür.
İzleyen makineye erişimi olan proje sahibi veya üyesi **Şimdi kontrol et** seçeneğini kullanabilir.
Makine istekleri birleştirir ve GitHub’ın istek sınırına uyar. Pencere kapalıyken de beş dakikada bir kontrol yapılır.
Agora bağlantısı varken sekme projeyi okuyamazsa yeniden yüklemek için **Yeniden dene** seçeneğini kullanın.

Projenin paylaşılan görev listesi varsa proje sahibi bir pull request veya issue üzerinde **Görev listesine ekle** seçeneğini kullanabilir.
**Görevler** sekmesi açılır ve **Bekleyen** sütununda öğeye bağlı bir görev oluşturulur. İncelemeyi atamak için kartta **Bir ajana ver** seçeneğini kullanın.
Aynı öğe için ikinci bir istekte var olan etkin görev kullanılır. Ajan inceleme raporuna türü belirtilmiş bir işlem önerisi ekleyebilir.
Pencere açıkken yeni önerileri görmek için **GitHub** sekmesinde **Taslakları yenile** seçeneğini kullanın. Taslakta önerinin hangi inceleme görevinden geldiği görünür.

Açık bir pull request veya issue için **İşlem taslağı oluştur** seçeneğiyle işlemi projeye kaydedin.
Taslakları görmek veya silmek için projenin **GitHub** sekmesini açın. Taslakları yalnızca Agora’nın sahibi görebilir.
Kaydettiğiniz metin Agora’da tutulur. GitHub’a işlem gönderilmez.
İnceleme görevi ekleme, taslak kaydetme ve silme işlemlerinin toplam sınırı kişi başına dakikada 10 istektir.

Bağlı makine üzerinden GitHub’daki öğeyi kontrol etmek için taslakta **İşlemi incele** seçeneğini kullanın.
Önizlemede makine, GitHub App, yorumun tam metni, güncel PR commit’i veya issue durumu ve güncelleme zamanı görünür.
Makine hazırlığı beş dakika saklar. İnceleme de ortak istek sınırına dahildir.
Agora ve makine destekliyorsa yorum veya incelemenin sonuna yalnızca bu işlemi tanımlayan bir HTML yorumu eklenir.
Metnin altında **Agora, gönderdiğini yeniden bulabilmek için GitHub'da görünmeyen bu satırı ekler** açıklamasını görürsünüz.
Bu satır metinle birlikte imzalanır ve gönderilir.

**Onayla ve GitHub’a gönder** seçeneğini etkinleştirmek için bağlantı ayarında `allow_actions = true` kullanın.
GitHub App’e ilgili **Issues** veya **Pull requests** alanında yazma izni verin.
Tarayıcı işlemi güvenilen cihaz anahtarıyla imzalar. Makine göndermeden önce kararın tam içeriğini, geçerli bağlantıyı ve öğenin güncel sürümünü doğrular.
**Son işlemler** listesi doğrulanmamış denemeler dahil makinedeki gönderim kayıtlarını gösterir.
Doğrulanmamış bir deneme aynı öğede yeni işlem yapılmasını engeller. Böyle bir denemede **GitHub’da kontrol et** seçeneğini kullanın.
Kapatma ve yeniden açma işlemleri makine istenen issue durumunu gördüğünde doğrulanır.
Yorum veya inceleme için öğede hem uygulamanın gönderdiği hem de imzalı metinle eşleşen tek bir kayıt bulunmalıdır.
Gizli satır varsa yalnızca aynı işlemin kaydı eşleşir. Böylece metni aynı olan iki deneme ayırt edilir.
**Kapalı issue için yeniden açma taslağı oluştur** seçeneğini kullanıp issue numarasını girin. Makine hazırlık sırasında issue’nun kapalı olduğunu doğrular.
Yerel hizmet süresi geçen hazırlık metinlerini düzenli olarak siler.
Makine en fazla 1.024 gönderim denemesi saklar; bunlar toplam 512 KiB’ı geçmez. Teslim edilmiş bir deneme 30 gün sonra silinir; günlük dolarsa en eski teslim edilmiş olanlar daha önce silinir. Sonucu bilinmeyen deneme kendiliğinden silinmez: yinelenen gönderimi önleyen odur. Yeni gönderimler ancak günlük bunlarla dolduğunda reddedilir.

## Makinenin kendi GitHub oturumuyla okuma

GitHub CLI (`gh`) oturumu açık bir makinede GitHub App kurmadan projenin açık pull request ve issue’larını okuyabilirsiniz.
Bu oturum yalnızca okuma için kullanılır. Makinedeki proje klasöründe şu komutu çalıştırın.

```
agora wing github connect
```

Makine klasörün `origin` uzak deposunu (github.com) okur, `gh` oturumuyla GitHub’dan depo bilgilerini ister ve projeyi deponun sayısal kimliğine bağlar.
Deponun adı değişse de bağlantı korunur. Özel depolardakiler dahil tüm başlıkları projeyi okuyabilen herkes görür.
`agora wing github disconnect` bu bağlantıyı kaldırır. GitHub App bağlantısı etkilenmez. Makinede uygulamaya bağlı olan proje zaten uygulama üzerinden okunur.
Makine `gh` belirtecini yalnızca kontrol sırasında okur ve GitHub’a gönderdiği okuma isteklerinde kimliğini doğrulamak için kullanır. Belirteci kaydetmez ve Agora’ya iletmez. GitHub’a yalnızca okuma istekleri gönderir.
Kapatmak için makinenin ilke dosyasında `github.gh_read = "off"` ayarını kullanın. `agora doctor` geçerli değeri gösterir.

## Depo bağlama

1. Projenin klasörünün bulunduğu bir makine seçin. **Projeler → Çalışma alanları** bölümünde proje kimliğini kopyalayın.
   Makine kendi GitHub kimlik bilgilerini kullanır.
2. Hedef depoya bir GitHub App kurun. Depoda **Issues**, **Pull requests**, **Checks** ve **Commit statuses** için okuma izni verin.
   Uygulama kimliğini, kurulum kimliğini ve deponun sayısal kimliğini not edin. Yalnızca seçtiğiniz depoyu görebilen bir uygulama kullanın.
3. İzleyen makinede yerel hizmetin veri klasörüne uygulamanın özel anahtarını `github-APP_ID.pem` adıyla koyun.
   Yalnızca hizmeti çalıştıran kullanıcıya erişim verin (Unix’te `0600`, Windows’ta yalnızca dosya sahibine izin veren ACL).
   Unix’te `agora doctor` dosyanın grubu veya diğer kullanıcılar tarafından okunabilen yapılandırılmış anahtarları bildirir.
   Aynı klasördeki `github.toml` dosyasına aşağıdaki örnekteki alanlarla bir bağlantı ekleyin.
4. Yerel hizmeti yeniden başlatın. İlk kontrol projenin GitHub sekmesinde görünür.
   Makinede projeyi okuyabilen diğer kullanıcılar özel depolardakiler dahil bağlı deponun PR ve issue başlıklarını da okuyabilir.
   Bağlantıyı eklemeden önce bu izinleri gözden geçirin.

Uygulama anahtarı ve kısa ömürlü okuma belirteçleri makinede kalır. Agora olay geçmişinde özel depoların başlıklarını da içeren sınırlı özetler saklar.
Bağlantıyı kaldırıp yerel hizmeti yeniden başlattığınızda projenin güncel akışı kaldırılır. Önceki raporlar Agora veritabanında ve yedeklerinde kalır.
İzlemeyi başka makineye taşımadan önce eski bağlantıyı kaldırın ve Agora’nın değişikliği görmesi için eski makinedeki hizmetin yeniden bağlanmasını bekleyin.

GitHub App kurulumunun kimlik doğrulaması için https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/authenticating-as-a-github-app-installation adresine bakın.

## Gönderilen işlemin sonucu bilinmediğinde

Makine GitHub’a başvurmadan önce her imzalı işlemi kaydeder ve kaydı saklar. İstek sırasında bağlantı kopar ve GitHub’ın yanıtı kaybolursa sonuç bilinmez.
Makine aynı işlemi iki kez göndermemek için o issue veya pull request üzerindeki yeni işlemleri reddeder (`unknown_previous_attempt`).
Kapatılan veya yeniden açılan issue için penceredeki kontrol GitHub’a bakarak sonucu belirler.
Yorum veya incelemeyi GitHub’da kendiniz kontrol edin. Ardından bağlı makinede yerel hizmet durmuşken (`agora down`)
penceredeki işlem kimliğiyle `agora wing github forget ACTION` komutunu çalıştırın.
Yalnızca sonucu bilinmeyen denemelerin kaydı kaldırılabilir. İletilen işlemlerin kayıtları aynı taslağın tekrar gönderilmesini önlemek için 30 gün tutulur.

## Örnek

Proje kimliğini ve sayısal kimlikleri kendi bağlantınızın değerleriyle değiştirin.

```toml
[[bindings]]
project_id = "id:your-project-id"
repository_id = 12345678
app_id = 234567
installation_id = 345678
```

## GitHub App webhook bildirimlerini alma

Depoyu izleyen makinede `github.toml` dosyasının başına `webhook_port = 9737` ve `webhook_host = "hooks.example.com"` ekleyin.
Bildirim alacak her bağlantıda `webhook = true` ayarını kullanın.
Yerel hizmetin veri klasörüne en az 32 yazdırılabilir ASCII karakterinden oluşan rastgele bir gizli değer kaydedin.
Dosyayı `github-webhook-APP_ID.secret` olarak adlandırın ve yalnızca sahibine erişim verin. Bu değer GitHub App özel anahtarından ayrıdır.

Uygulamanın webhook adresini `https://hooks.example.com/github/webhook/APP_ID` olarak ayarlayın ve GitHub App ayarlarında aynı gizli değeri kullanın.
Pull request, issue ve push olaylarına abone olun. HTTPS bağlantısını izleyen makinenin ters vekil sunucusunda sonlandırın.
Bu yolu `127.0.0.1:9737` adresine yönlendirin. Yapılandırılmış Host değerini, GitHub başlıklarını ve özgün istek baytlarını Content-Length ile birlikte iletin.
Yerel hizmet en fazla 1 MiB gövde kabul eder. İstek gövdesini iletmeden önce vekil sunucuda tamponlayın.
Örneğin nginx için `proxy_request_buffering on;` kullanın. Yavaş gelen gövdeler dört çalışanın tamamını meşgul edip çekirdek kuyruğundaki bildirimleri geciktirebilir.
Yerel portu dışarıya açmayın. Bildirim ayarlarını veya gizli değeri değiştirdikten sonra yerel hizmeti yeniden başlatın.
Ayarın açıklamasını nginx vekil modülü belgelerinde (`proxy_request_buffering`) bulabilirsiniz.

Yerel hizmet doğruladığı bildirimi kaydettikten sonra alındığını bildirir. Özel gelen kutusunda en fazla 2.048 alındı kaydı tutar.
Yinelenen istekleri tanımak için iletilen bildirimlerin kayıtlarını 30 gün saklar. Başarısız gönderimleri GitHub’ın teslim günlüğünden yineleyebilirsiniz.
Düzenli kontroller bir bildirim kaçırıldığında da listeleri güncel tutar. Hizmet yuvalı günlüğe geçerken eski anlık görüntüyü `github-webhook-inbox.json.migrated` adıyla arşivler.
Alıcının eski sürüme döndürülmesi desteklenmez. Eski program eski günlüğü yeniden oluşturursa yeni alıcı her iki kopyayı korumak için başlamayı reddeder.
Yuva sırası bozulduğunda da bildirim alımı durur ve günlük dosyaları yerinde kalır.

Projenin **Son GitHub olayları** bölümünde doğrulanmış öğe etkinlikleri ve push işlemleri görünür.
Her doğrulanmış push kaydı GitHub’ın bildirdiği tam referansı ve nesneyi gösterir.
Ofis’teki yerel Git geçmişi ayrı tutulur ve seçilen çalışma alanındaki commit’leri gösterir.

## Yerel commit’leri daha erken bildirme

Yerel hizmetin `github.toml` dosyasının başına `local_post_commit = true` ekleyip hizmeti yeniden başlatın.
Erken kontrol istediğiniz çalışma alanında çalıştırılabilir `post-commit` dosyasına aşağıdaki satırları ekleyin. Mevcut komutları koruyun.

```sh
agora wing github post-commit
```

Yerel hizmet özel bir klasör kullanıyorsa `--data` ile aynı klasörü belirtin. Hizmet art arda gelen sinyalleri birleştirir ve mevcut Git izleyicisiyle çalışma alanlarını kontrol eder.
Geçerli HEAD değerini kendisi okur. Komut referans veya nesne kimliği taşımaz ve GitHub’a bir şey göndermez.
Push işlemleri yine GitHub’dan gelen kayıtlara göre doğrulanır.
