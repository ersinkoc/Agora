# Dosyaların konumları ve okunma biçimleri

Agora bu makinenin dosyalarını **Agora klasöründe** tutar. Aşağıdaki yollar bu klasöre göredir.
`AGORA_HOME` tanımlıysa Agora o klasörü, aksi hâlde `~/.agora` klasörünü kullanır.
Windows’ta `AGORA_HOME` tanımlı değilse PowerShell’de `$env:HOME` değerine bakın.
Bu değişken tanımlıysa Agora `$env:HOME\.agora` klasörünü,
tanımlı değilse `$env:USERPROFILE\.agora` klasörünü kullanır. Kurulumu tamamlanmış bir makinede
`agora status` komutu `machine.toml` dosyasının yolunu gösterir.

## Sizin veya sizin adınıza bir ajanın yazabileceği dosyalar

| Yol | İçerik | Nasıl okunur |
| --- | --- | --- |
| `themes/NAME.json` | Terminal istemcisi teması (`agora manual themes`) | Doğrudan klasördeki `*.json` dosyaları ada göre listelenir (en fazla 200). 256 KiB üzerindekiler okunmadan reddedilir. Kullanılan dosya değişirse yeniden okunur. |
| `layouts/NAME.json` | Terminal istemcisinde kayıtlı yerleşim (`agora manual layouts`) | En fazla 50 yerleşim listelenir. Ad en fazla 60 karakterdir. 256 KiB üzerindeki dosyalar okunmadan reddedilir. |
| `keybindings.json` | Terminal istemcisinin tuşları (`agora manual keys`) | `agora tui` başlarken okunur. 64 KiB üzerindeki dosyalar okunmadan reddedilir. Sorun çıkarsa varsayılan tuşlar geçerli kalır. |
| `manifests/NAME.toml` | Bu makineye eklenen ajan türünün nasıl başlatılacağı ve durumunun nasıl okunacağı | Yerel hizmet başlarken okur. Türleri listelemeden veya ajan başlatmadan önce yeni ve değişen dosyaları okur. Ayrıştıramadığı dosyayı atlar. `agora agent kinds` okunan türleri listeler, `agora doctor` atlanan dosyayı belirtir, `agora agent explain` ekran kuralını sınar. |

Tema veya yerleşim yazdıktan sonra kullanacak kişiye nasıl seçeceğini anlatın. Tema için `agora tui` içinde `t` tuşuna basın.
Yerleşim için komutlardan **“NAME” yerleşimini kullan** seçeneğini seçin. Kısayol dosyası `agora tui` bir sonraki kez başladığında uygulanır.

## Terminal istemcisinin tuttuğu dosyalar

| Yol | İçerik |
| --- | --- |
| `tui-theme` | Kullanılan temayı belirten tek satır. `terminal`, `built-in ID`, `file dark NAME.json` veya `file light NAME.json` olabilir. |
| `tui-layout.json` | Kullanılan yerleşim (`{ "version": 1, "layout", "focus", "zoom" }`) |

İstemci bu dosyaları siz seçim yaptığınızda yazar. `tui-theme` başka bir değer içeriyorsa tema kullanılmaz.

## Makine sahibinin dosyaları

Makine sahibi istemedikçe bu dosyaları değiştirmeyin. Önce değişikliği kendisine gösterin.

| Yol | İçerik |
| --- | --- |
| `machine.toml` | Makinenin rolleri, açılacak arayüz, Agora adresi ve klasörü. İlk çalışmada `agora` tarafından yazılır. Gizli bilgi içermez. |
| `data/policy` | Makine sahibinin izinlerini `key = value` satırlarıyla belirtir. Yorumlar için `#` kullanın. Agora bu izinleri genişletemez. Çoğu ayar başlangıçta okunur. Yerel hizmet çalışırken `signed_commands`, `flow` ve `resume.restore_permissions` değişikliklerini izler. Anlaşılmayan bir satır varsa izinleri atlayan başlangıç seçenekleri reddedilir. Dosya okunamıyorsa, `signed_commands` satırında `=` yoksa veya değer virgülle ayrılmış komut adlarından oluşmuyorsa değişiklik yapan her komut için izin gerekir. `agora doctor` dosyanın nasıl yorumlandığını gösterir. |
| `data/trusted-devices` | Makinenin imzalarını kabul ettiği cihazlardır. Yalnızca `agora wing trust --from-hub` ve `agora wing untrust DEVICE_ID` ile değiştirin. Bunların arasından sahibine ait olanlar `data/trusted-devices.owners` içinde listelenir. Bu cihazlar Agora’daki sahip listesinden onayla veya elle eklenir. Yalnızca bu cihazlar Agora adres kaydını doğrulayabilir (ADR-0086). `agora wing trust --from-hub` daha önce güvenilen veya başka bir cihazdan onaylanan cihazları işaretlemenizi önerir. |

## Yalnızca Agora’nın yazdığı dosyalar

Bunları hiçbir zaman düzenlemeyin. Anahtarları, sertifikaları ve yerel hizmetin kendi durumunu içerirler.

| Yol | İçerik |
| --- | --- |
| `node.sock` | Yerel hizmetin denetim soketi (`agora manual scripting`) |
| `data/` | Yerel hizmetin ajan kayıtları, sohbet geçmişi, gizli değerleri ve Mesh kimlikleri. Saklanan gizli değerlerin adlarını `agora wing secret list` ile görebilirsiniz. |
| `data/sessions/ledger.json`, `data/sessions/ledger-last.json` | bu makinenin ajan listesi ve onun ikinci kopyası. Liste bozulur ya da kaybolursa yerel hizmet kopyayı kullanır ve çalışan ajanlar sürer. Baştan başlamak için ajanları ve hizmeti `agora down --agents` ile durdurun, sonra iki dosyayı da silin |
| `data/sessions/ledger.json.unreadable-…` | Yerel hizmetin okuyamadığı eski ajan listesinin kopyası. `agora doctor` ve `agora status` yolunu gösterir. Liste boşsa `agora agent list` aynı uyarıyı standart hata akışına yazar. Uyarıyı kaldırmak için kopyayı bu klasörün dışında güvenli bir yere taşıyın. |
| `link/` | Makinenin `agora join` veya `agora wing enroll` ile aldığı Agora bağlantı sertifikası |
| `hub/` | Agora’nın çalıştığı makinedeki veritabanı ve anahtarların varsayılan klasörü |
| `hub/hub.db.before-raise` | Agora'nızın veritabanının, biçimini değiştiren bir güncellemeden önceki hâli. 7 gün saklanır, sonra silinir; `agora status` adını söyler. O zamandan beri silinenler hâlâ içinde olabilir. Güncellenen program açılmadan bir hatayla sonlanırsa Agora onu kendiliğinden geri koyar |
| `hub/ca.pem` | Agora’nızın sertifika yetkilisinin herkese açık sertifikası. Konumunu `agora hub ca path` ile bulun. `hub/ca.key` özel anahtarını gizli tutun: tek kopyası, yedeğinizle birlikte yalnız sizin okuyabildiğiniz bir yerde sakladığınız kopya olsun. |
| `hub/releases/` | Diğer makineler için program kopyaları yalnızca Agora'nızı çalıştıran makinede tutulur. Yalnızca başka bir Agora'ya bağlanmış makinedeki eski kopyalar silinebilir. |
| `hub/backups/` | Agora burada yalnızca `agora hub backup` komutunu çalıştırdığınızda bir veritabanı kopyası oluşturur. Varsayılan olarak kendi adlandırdığı en yeni yedi kopyayı saklar. Ayrı anahtar dosyaları kopyaya girmez. Bir kopyayı `hub/ca.pem` ve gizli `hub/ca.key` ile birlikte bu klasörün dışında saklayın: bu iki dosya olmadan geri yüklerseniz her makinenin yeniden katılması gerekir. Yedekten sonra açılan, üstlenilen veya raporlanan görevler geri gelmez. Otomatik temizliğin dokunmayacağı bir kopya için `agora hub backup FILE` kullanın ve Agora'nın `hub-<zaman damgası>.db` biçiminden farklı bir ad seçin. |
| `logs/hub.log`, `logs/node.log` | Günlükler. Agora’nın kendi satırları UTC saatiyle başlar (`2026-12-24T06:52:03Z`). Başlangıçta 5 MiB’ı aşan dosyanın adına `.1` eklenir. Bu işlem yalnızca hizmeti Agora kendisi başlattığında yapılır; bir terminalde elle çalıştırdığınız bir hizmet için yapılmaz. |
| `worktrees/` | Ajanlar için oluşturulan Git çalışma ağaçları (`agora agent start KIND --worktree`) |
| `agents/` | `agora agent install NAME --list FILE --root-key KEY` ile kurulan programlar |
| `adapters/` | `agora adapter install NAME` ile kurulan bağdaştırıcılar |
| `m/` | Her ajanın kendi Mesh soketi (`agora manual mesh`) |
| `run/` | Yerel hizmetin ve ajanları çalışır tutan sürecin çalışma sırasında kullandığı kilit, soket, anahtar ve süreç dosyaları |
| `tui-device.p8` | Bu makinede terminal istemcisinde onayladığınız işlemleri imzalayan cihaz anahtarı. Gizli tutun. |

`agora wing run --data DIR` yerel hizmetin veri klasörünü seçer. Agora bağlantısı yine Agora klasöründeki `link/` üzerinden kurulur.
Kayıtlı bir yerel hizmet `--data` ile başlatıldığında bağlantı klasörünü yazdırır. Ayrı bir yerel hizmet çalıştırmak için farklı bir `AGORA_HOME` belirleyin.
Agora’ya bağlanması gerekiyorsa farklı bir hizmet kimliğiyle kaydedin.

`agora join` veya yeniden kayıt, yerel hizmetin zaten çalıştığını söylüyorsa yeni bağlantıyı kullanmak için `agora down`, ardından `agora` çalıştırın.

Gizli değerleri yazdığınız dosyalara koymayın. `agora wing secret set NAME` değeri standart girdiden okur ve bu makinede saklar.

`agora hub restore FILE` komutunu çalıştırmadan önce `agora down` ile Agora’yı durdurun. Yedekteki son adres kaydında belirtilen
sertifika yetkilisi `ca.pem` dosyasındakinden farklıysa komut uyarı verir ve veritabanını yine de geri yükler.
Diğer yetkiliye kayıtlı makinelerin yeniden katılması gerekebilir. Önceki veritabanı geri yüklenen dosyanın
yanında saklanır. Bu Agora’yı `hub import` ile taşıdıysanız son adres kaydı hâlâ önceki yetkiliyi gösterebilir.
Yedekte okunabilir bir kayıt yoksa yetkililer farklı olsa bile uyarı görmeyebilirsiniz.

Linux veya macOS üzerinde 0.3.95 ya da daha eski bir sürümle alınmış yedek dosyalarını saklıyorsanız diğer kullanıcıların bunları okuyamaması için `chmod 600 FILE` çalıştırın.

## Agora bu makinenin güncellemesini reddettiğinde

`agora doctor` bir güncellemenin kaydedilemediğini bildiriyorsa (`hub-event-refused`) Agora’da aynı numarayla farklı bir güncelleme vardır.
Makine ajanları çalıştırmaya devam eder ama tekrar denese de güncellemeleri Agora’ya ulaşmaz.
Bu makinede yeniden başlamak için sırayla `agora down`, `agora wing reset-buffer` ve `agora` komutlarını çalıştırın.
Bekleyen güncellemeler destek incelemesi için `data/events/events.refused.<time>.log` dosyasına ayrılır.
Agora bu dosyayı silmez. `agora doctor` dosyanın adını gösterir. Makine o anda çalıştırdıklarını Agora’ya bildirir. Bekleyen güncellemeler gönderilmez.
Yerel hizmet çalışırken veya reddedilen güncelleme yoksa sıfırlama komutu hiçbir işlem yapmaz. Reddi numarasıyla birlikte hata olarak da bildirin.

## Masaüstü uygulamasını bağlama

Uygulamada Agora’nızın adresini ve bağlantı noktasını girin. **Bu adresten al** seçeneğini kullanın veya Agora’nın çalıştığı makinedeki
`agora hub ca` çıktısının tamamını **CA sertifikası** alanına yapıştırın. Aynı makinede `agora hub fingerprint` çalıştırın.
SHA-256 parmak izinin tamamını uygulamadakiyle karşılaştırın. Fark varsa durun ve adresle sertifikayı kontrol edin.
Eşleşiyorlarsa, görünüyorsa **Parmak izleri eşleşiyor** kutusunu işaretleyin ve **Bağlan** düğmesini kullanın. Sertifika değiştiğinde kontrolü yineleyin.

Masaüstü uygulaması ayrı güncellenir. Yerel hizmeti güncellemek uygulamayı güncellemez; yeni sürüm için masaüstü yükleyicisini kullanın.

## Web penceresinin tarayıcıda sakladıkları

Web penceresi aşağıdaki verileri tarayıcıda tutar. Temaları, yerleşimleri ve kısayolları ilgili konuda açıklanan biçimde dosyaya aktarabilir ve tekrar içe alabilirsiniz.
Eklentiler dışa aktarılmaz. Bir eklentiyi yeniden yüklemek için paketini kullanın veya klasöründen `agora plugin pack FOLDER` ile paket oluşturun.

| İçerik | Dosya | Konu |
| --- | --- | --- |
| Temalar | `theme.json` | `agora manual themes` |
| Yerleşimler | `layout.json` | `agora manual layouts` |
| Kısayollar | `keybindings.json` | `agora manual keys` |
| Eklentiler | Paket dosyası | `agora manual plugins` |

Bir pencerede ajan adlarını, hesap gruplarını, projeleri veya çerçeve renklerini değiştirdiğinizde aynı tarayıcıdaki
diğer pencereler de güncellenir. Güncellemeden sonra **Yeniden yükle** düğmesini masaüstünde durum çubuğunda, telefonda üst çubuğun altında bulabilirsiniz.

Bitmiş bir sohbet ajanının kayıtlı konuşmasını, makinesindeki hizmet yeniden başladıktan sonra da okuyabilirsiniz.

Sona eren bir sohbet yüklenmezse **Yeniden dene** seçeneğini kullanın. Makinede ajanın kaydı artık yoksa ne **Devam et**
ne de **Yeniden başlat** kaybolan konuşmayı geri getirebilir. Yeni bir konuşma için **Ajan başlat** seçeneğini kullanın.

Telefonda, sona eren terminal ajanının özetinde **Son çıktı** ile saklanan son ekranı ve son satırları okuyabilirsiniz.
Bu ekrana yazamazsınız. Makine en son biten 16 ajanın çıktısını en fazla 24 saat bellekte tutar. Toplam 8 MiB sınırına
ulaşılırsa eski çıktılar daha erken silinebilir. Ajanı yeniden başlattığınızda, kaldırdığınızda veya o makinede Agora’yı
yeniden başlattığınızda çıktı silinir.

Başka bir cihazı kaldırmak için **Ayarlar → Cihazlar ve güven** bölümünü açın. Onaylamadan önce kaç oturumun kapanacağına
ve bu oturumları başka hangi cihazların kullandığına bakın. Bu pencerenin oturumu açık kalır. Makineleriniz kaldırılan
cihazdan gelen yanıtları artık kabul etmez. Kaldırdıktan sonra kapatılan oturum sayısına bakın. Sayı sıfırsa veya
görünmüyorsa **Oturum ve kilit** bölümünden eski oturumları kontrol edip kapatın.

Güncelleme sırasında sohbet ajanı çalışmayı sürdürse bile sırasını bekleyen bir mesaj gönderilmemiş olabilir.
Yeniden başlatma sonrasında konuşmada **Gönderilmedi** işaretini arayın. **Yeniden gönder** ile saklanan metni mesaj
kutusuna geri alın. Göndermeden önce metnin sonunu kontrol edin ve eksik görselleri yeniden ekleyin.

Mesajın ulaşıp ulaşmadığı belli değilse yeniden göndermeden önce konuşmadaki son mesajları kontrol edin.

Aynı tarayıcı sekmesi, gönderilmemiş sohbet metinlerini ve görsellerini, ayrıca yarım kalmış bir görevin metnini güncelleme için olanlar dahil sayfa yenilemelerinde saklar. Bu taslaklar yukarıdaki dosyalarla dışa aktarılmaz. Bekleyen görseller taslaklar arasında 1,5 MiB'lık bir alanı paylaşır; bir görsel saklanamayacaksa güncelleme uyarısı yenilemeden önce bildirir veya etkilenen sohbeti adlandırır. Başka bir kullanıcı olarak veya başka bir Agora’da oturum açtığınızda kayıtlı taslaklar silinir. Terminal ayarları ve listeden kaldırdığınız ajanlar aynı tarayıcıdaki diğer pencerede de hemen güncellenir.

### Konuşmadaki görseller

Gönderdiğiniz bir görseli büyütmek için seçin. Oklarla aynı mesajdaki görseller arasında geçiş yapın.
**Görseli kaydet** düğmesi ekrandaki görseli indirir. Yalnızca önizleme kaldıysa düğme görünmez.
Konuşmaya dönmek için Esc tuşuna basın.

## Örnek

Yeni bir klasör açın. `agora manual themes` çıktısının sonundaki JSON örneğini bu klasöre
`slate-teal.json` adıyla kaydedin. Terminali bu klasörde açın.

Windows’ta PowerShell ile şu komutları çalıştırın.

```powershell
$folder = if ($env:AGORA_HOME) {
    $env:AGORA_HOME
} elseif ($env:HOME) {
    Join-Path $env:HOME '.agora'
} else {
    Join-Path $env:USERPROFILE '.agora'
}
$themes = Join-Path $folder 'themes'
New-Item -ItemType Directory -Force -Path $themes | Out-Null
Copy-Item -LiteralPath .\slate-teal.json -Destination $themes
agora tui
```

Linux veya macOS’ta şu komutları çalıştırın.

```sh
mkdir -p "${AGORA_HOME:-$HOME/.agora}/themes"
cp slate-teal.json "${AGORA_HOME:-$HOME/.agora}/themes/"
agora tui
```

`agora tui` içinde `t` tuşuyla temayı listede görebilirsiniz. Kullanılamayan dosyanın yanında “kullanılamıyor”, altında tüm nedenleri görünür.

## Nesne deposunu paylaşan Git çalışma kopyaları

`git clone --reference` veya `git clone --shared` ile oluşturulan bazı çalışma kopyaları başka bir yerel Git dizinindeki nesneleri kullanır.
Bu kopyada değişiklikleri görüntülemek ve çalışma ağacı oluşturmak için yerel hizmetin çalıştığı makinede aşağıdaki komutu kullanın.

```sh
agora wing trust-alternates /path/to/checkout
```

Başvuru depolarını doğruladıktan sonra, o konumda ajan başlatmadan veya sürdürmeden önce komutu çalıştırın.
Bitene kadar çalışma kopyasını ve başvuru depolarını kullanmayın. Yerel hizmet çalışmalıdır.
Özel yollar kullanıyorsa aynı `--data` ve `--socket` değerlerini belirtin.
Hizmet çalışma kopyasında, ilişkili çalışma ağacında veya başvuru deposunda bir ajan olduğunu biliyorsa kayıt reddedilir.
Komut doğrudan yerel nesne depolarının mutlak yollarını destekler. HTTP, zincirleme alternatifler ve yönlendirilmiş nesne dizinleri reddedilir.

Yerel hizmet kaydı makinede özel olarak saklar. Dosyalar veya başvuru dizinleri değişirse Git bu çalışma kopyası ve ondan türeyen çalışma ağaçları için yanıt vermeyi bırakır.
Yeniden kaydetmeden önce yeni ayarları doğrulayın. Kaydı kaldırmak için `agora wing trust-alternates /path/to/checkout --untrust` çalıştırın.
Kayıtlı çalışma kopyalarını `agora doctor` ile görebilirsiniz.

Bu koruma ajan sınırlamasına dayanır. Sınırsız çalışan bir ajan sizin hesabınızı kullanır ve bu kayıtlar dahil hesabınızın dosyalarını değiştirebilir.

## İzinleri geri yükleme ilkesi

Yerel hizmet kesintiye uğramış bir ajanı sürdürmek için yeni süreç başlattığında varsayılan olarak sahibinin başlangıçta açıkça seçtiği izin ayarını geri yüklemeye çalışır.
Ajanın çalışırken bildirdiği sonraki ayar başlangıç seçimi sayılmaz. Güncel ajan tanımı, makine ilkesi ve sınırlamalar geçerliliğini korur.
Ajan oturum kimliği vermediyse sahip **Yeniden başlat** ile aynı izin kontrollerinden geçen yeni bir konuşma başlatabilir.
Kayıtlı oturum kimliği varken yeni konuşma başlatırsanız olağan başlangıç kuralları uygulanır.

Makine sahibi geri yüklemeyi kapatmak için `data/policy` dosyasına aşağıdaki satırı ekleyebilir.

```text
resume.restore_permissions = false
```

Yerel hizmet başlangıç seçimini geri yüklemeden önce dosyayı yeniden okur. Varsayılana dönmek için satırı kaldırın veya `resume.restore_permissions = true` yazın.
Bu ayar çalışmakta olan ajanı etkilemez.

Kayıtlı seçim sormadan çalışmak olduğu halde ajan onay isteyerek başlarsa penceredeki kilit nedenini açıklar. Şu iletilerden birini görürsünüz.

- “Bu makinede ajanların işlem yapmadan önce onay istemesi gerekiyor” geçerli makine kurallarının onay gerektirdiğini belirtir.
- “Bu makinede önceki izin ayarını geri yükleme seçeneği kapalı” yerel ayarın geri yüklemeyi kapattığını belirtir.
- “Kayıtlı izin ayarı artık uygulanamıyor” seçimin artık kullanılamadığını belirtir. Örneğin ajan bu seçeneği kaldırmış olabilir.

## Akış izni

Makinede yerel hizmeti çalıştıran kullanıcı olarak `agora wing flow status` komutunu çalıştırın.
İzni `agora wing flow off`, `agora wing flow give` veya `agora wing flow give_and_check` ile belirleyin.
Son iki seçenek ajanların akış görevi almasını sağlar. `give_and_check` denetimlere de izin verir.
Hizmet `--data DIR` ile başladıysa komutlarda aynı değeri kullanın. Hizmet ayarı Agora’ya bildirdiğinde pencerede görürsünüz.
Diğer izinlerin ilke kayıtları korunur. `docs/guides/flow-permission.md` kılavuzu penceredeki **Akış izni** bölümünü açıklar.

Akış iznini kapatırsanız bu makinede sırada bekleyen görevler geri döner ve çalışan denetimler durur.
`give` seçeneğine geçmek de çalışan denetimleri durdurur. Bu kurallar hem yerel hem paylaşılan panolarda geçerlidir.

## Windows’ta kısıtlı ajanlar

Windows’ta makine etkinleştirmedikçe sınırlama kapalıdır. Kısıtlı ajan hesabınızın kayıt defterini (`HKCU`) okuyamaz.
Profilinizdeki dosyalar gibi ayarlarınız, kurulu program adlarınız ve ilkeleriniz de erişime kapalıdır.
Windows PowerShell 5.1 ve PowerShell 7 her başlangıçta `HKCU` içinden bir ilke değeri okudukları için kısıtlı ajanda başlamaz.
Ajanın kabuğu `cmd` olur. `agora doctor` nedenini açıklar. Bu davranış kayıt defterinizi koruyan kuralın sonucudur. Hata bildirmeniz gerekmez.

## Windows’ta ortak Git klasörünü kontrol etme

Git, `.git/index.lock` dosyasının zaten var olduğunu bildirirse diğer komutların bitmesini bekleyin.
Bu klasörde herhangi bir Git komutu çalışırken kilidi silmeyin veya yeniden adlandırmayın. Boş bir
dosya da kullanımda olabilir. Kilidi kimin tuttuğunu anlayamıyorsanız dosyaya dokunmayın ve klasörü
paylaştığınız kişilere sorun.

Projenin terminalinde durumu kontrol ederken Git’in dizini güncellemesini şu iki komutta önleyebilirsiniz:

- `git --no-optional-locks status --short` kayda hazırlanan, henüz hazırlanmayan ve izlenmeyen dosyaları listeler.
- `git -c diff.autoRefreshIndex=false diff HEAD` izlenen dosyalarda son kayıttan bu yana yapılan
  değişiklikleri gösterir. `--raw` eklerseniz yalnızca zaman damgası değişen dosyalar da listelenebilir.

Bu seçenekler yalnızca o komut için geçerlidir. Kilidi kaldırmaz ve ajanların Git’i nasıl çalıştırdığını değiştirmez.
