# Hub'ı yedekleme ve yönetme

Komutları hub'ın çalıştığı makinede sahibi olarak kullanın. Önce `agora status` ile hizmetleri
kontrol edin. Özel hub klasöründe her `agora hub` komutuna aynı `--hub-dir DIR` seçeneğini ekleyin. FILE ve DIR
yerine kendi yollarınızı yazın; boşluk içeren yolları tırnak içine alın. Windows PowerShell'de
gerçek klasörü `machine.toml` içindeki `hub_dir` gösterir. Varsayılan klasör için
[ayar klasörünü bulun](install.md#find-your-settings-in-powershell).

**Hub makinesi kaybolmadan hazırlanın.** Veritabanı yedeği `agora hub import` ile verileri yeni
makineye taşır. Eski sertifika yetkilisi dosyaları yoksa bütün makineler yeniden katılmalıdır.
Makinelerin otomatik geçişi için
[hazır bir kopya](add-a-machine.md#if-you-lose-the-machine-running-your-agora) kurun veya güncel
dışa aktarma ve sahibi olarak oturum açıp terminaline güvendiğiniz, önceden katılmış bir makine
saklayın. Hub çalışırken `agora hub record` ile kayıtlı adresi kontrol edin. Adres yoksa hub'ı
[ağdan erişilebilir](remote-hub.md) yapıp pencerede sahibi olarak onaylayın. Yalnızca loopback
dinleyen hub adres kartı sunmaz.

~~~powershell
$hubDir = Join-Path $agoraHome 'hub'
agora hub ca path --hub-dir $hubDir
~~~

PowerShell `$hubDir` değerini boşluk içerse de tek argüman olarak iletir. Yolu doğrudan yazarsanız
tırnak kullanın: `agora hub ca path --hub-dir 'D:\Team files\hub'`.

## Hub'ı güncelleme

Önce aşağıdaki ilk adımla yedek alın. Hub makinesinde `agora update --check` ile sürümü kontrol edin.
Güncellemek için önce bu makinede, sonra bağlı makinelerde `agora update` çalıştırın.
`agora --version` kurulu sürümü, `agora status` çalışan sürümleri gösterir. Eski sürüm çalışıyorsa
hizmetleri [yeniden başlatın](install.md#every-day) ve `agora status` ile tekrar kontrol edin.

## Aynı makinede eski veritabanına dönme

1. Hub çalışırken `agora hub backup` çalıştırıp yazdırdığı yolu kaydedin. Hub, otomatik
   adlandırdığı son yedi yedeği varsayılan olarak tutar. Kendiniz saklayacağınız kopyaya
   `agora hub backup FILE` ile `my-hub-before-move.db` gibi yeni bir ad verin; Agora'nın
   `hub-<zaman damgası>.db` biçimini kullanmayın. Otomatik temizlik yalnızca bu biçimdeki dosyaları
   sayar. Kopyayı gizli tutun: geçmişi, onayları, denetim kayıtlarını, oturumları, bekleyen tek
   kullanımlık kodların özetlerini, parola ve izleme belirteci özetlerini ve ayarları içerir.
   Sertifika yetkilisinin özel anahtarı gibi ayrı dosyaları içermez. Linux veya macOS'ta Agora
   0.3.95 ya da önceki sürümle alınmış yedeğin izinlerini `ls -l FILE` ile kontrol edin; sizden
   başkası okuyabiliyorsa taşımadan önce `chmod 600 FILE` çalıştırın. Yalnızca kendi sakladığınız
   dosyayı geri yükleyin: okunabilir bir veritabanındaki her değişiklik saptanamaz.
2. Mevcut durumun ayrı bir kopyasını alın. Hub'ı hizmet yöneticisiyle veya kendiniz başlattıysanız
   `agora down` ile durdurup `agora status` ile kontrol edin.
3. `agora hub restore FILE` çalıştırın. Eski veritabanı `hub.db.before-restore` adıyla yanında
   kalır; sonraki kopyalara `-2`, `-3` eklenir ve öncekiler değiştirilmez. Her kopya eski
   veritabanı kadar yer tutar; gerek kalmayanları silin. Yedekten sonraki değişiklikler
   kaybolabilir.
4. Hub'ı her zamanki gibi başlatıp `agora doctor` ve `agora hub machines` ile makinelerin
   bağlantısını kontrol edin.

## Veritabanını yeni makineye taşıma

Planlı taşımada çalışan hub'da `agora hub export FILE` kullanın. Dışa aktarma geçmişi ve oturum
verilerini içerir; gizli tutun. Eski hub'ı durdurun. Hedefte hub durmuşken
`agora hub import FILE --hub-dir DIR` komutunu boş klasörde çalıştırın. Dışa aktarma sertifika
yetkilisinin özel anahtarını içermez. Mevcut makinelerin güveni korunacaksa ilk başlatmadan önce
[sertifika taşıma yönergelerini](../design/backup-restore.md) izleyin. Yeni sertifika yetkilisinde
[makineleri yeniden katın](add-a-machine.md).

**Sertifika yetkilisi farklı bir Agora'ya katılan makine temiz bir etkinlik kaydı başlatır.** Yeniden kurduğunuz kendi hub'ınız da
buna dahildir. O Agora, o anda geçerli olanı (projeler, çalışan ve sürdürülebilir ajanlar, bekleyen istekler, makinede tutulan panonun
açık kartları) ve sonrasını görür. Hiçbir ajan durmaz. Önceki etkinlik kaydı makinede, Agora klasöründeki `data/events/` içinde kalır.
`agora doctor` saklanan her dosyayı boyutuyla gösterir; dosyayı yalnızca siz silersiniz. İlk Agora'ya dönmek bu kaydı sonradan
göndermez. İmzaladığınız bir devralma ve kendi sertifika dosyalarıyla taşınan hub aynı kayıtla sürer.

**Kurulumdan önce içe aktarırsanız** varsayılan hub klasöründe bile `agora` veritabanına dokunmaz.
Hub'ı elle başlattığınızı varsayar. `agora hub run --listen ADRES:PORT --hub-dir DIR` çalıştırın.
İçe aktardığınız klasörü ve makinelerin erişebileceği bir adresi kullanın. Terminali açık tutun.
İkinci terminalde `agora hub machines --hub-dir DIR` ile kontrol edin. İçe aktarma `machine.toml` oluşturmaz.

**Yeni makinede kendi sertifika yetkilisiyle normal `agora` komutunu kullanmak için önce kurulum yapın.**

1. `agora` çalıştırın, 1'i seçin ve yalnızca bu bilgisayardan bağlantı kabul edin. `agora status` ile kontrol edin.
   Yeni hub'ı `agora hub backup FILE` ile dışa aktarma dosyasından farklı bir dosyaya yedekleyin. `agora down`
   çalıştırıp iki hizmetin de durduğunu kontrol edin.
2. Hedef klasörü tekrar kontrol edin. Yalnızca bu yeni kurulumda `agora hub import EXPORT --hub-dir DIR --replace`
   çalıştırın. EXPORT dışa aktardığınız dosya, DIR yeni kurulumun hub klasörüdür. Komut yeni veritabanını kenara
   alır ve bu bilgisayarın sertifika yetkilisini korur.
3. `agora` çalıştırın. Makine 20 saniye içinde bağlanamazsa `agora status` ile kontrol edin. Hub çalışıyor ama
   yerel hizmet bağlı değilse `agora hub machines` ile taşınan makine adlarını doğrulayın. Yerel hizmet hâlâ
   içe aktarmadan önceki bağlantıyı kullanıyor olabilir.
4. Yerel hizmet bağlıysa bu adımı atlayın. Hub makineyi reddettiyse sahibine danışın.
   İçe aktarma öncesindeki bağlantıyı değiştirmek için `agora pair open` çalıştırın. **Aynı bilgisayarda** başka bir
   terminalde `agora join 127.0.0.1:7443 --id YENI-AD --replace` çalıştırın. `agora status` çıktısındaki portu
   ve kullanılmayan bir makine kimliğini yazın. Onaylamadan önce [sayıları karşılaştırın](add-a-machine.md#4-compare-the-number-and-approve).
   Ardından `agora down`, `agora` ve `agora status` çalıştırın. Yerel hizmetin bağlandığını doğrulayın.
   Diğer makineleri yeniden katmadan önce [ağ adresini ayarlayın](add-a-machine.md#1-let-your-agoras-machine-listen-on-your-network).

## Hub makinesi kaybolduğunda yedekten kurtarma

Eski `ca.pem` ve `ca.key` dosyalarını sakladıysanız ikisini de boş hub klasörüne koyup
`agora hub restore FILE --hub-dir DIR` çalıştırın.
[Sertifika taşıma yönergelerini](../design/backup-restore.md) izleyin. Mümkünse hub'ı eski adresinde
başlatın. Adres değiştiyse makineleri yeni adrese yönlendirin. Eski sertifika yetkilisi ve aynı
adresle yapılan geçici geri yükleme denemesinde çalışan yerel hizmet yeniden başlatılmadan bağlandı
ve çalışan sahte ajan etkin kaldı.

Sertifika yetkilisi dosyaları da kayıpsa eski hub'ın kapalı olduğunu doğrulayın. Yeni makinede
`agora hub import FILE --hub-dir DIR` komutunu boş klasörde çalıştırıp hub'ı erişilebilir adreste
başlatın. Komut yeni sertifika yetkilisi kurulacağını bildirir. Parmak izini `agora hub fingerprint`
ile karşılaştırın, yeniden oturum açın ve [bütün makineleri yeniden katın](add-a-machine.md).
Çalışan yerel hizmet, hub yokken ajanları çalıştırır. Her makinenin çevrimiçi olup olmadığını
kontrol edin. Yeni hub'ın adresi ve sertifika yetkilisi değiştiyse, zaten çalışan yerel hizmet
katıldıktan sonra bile eski adresi aramayı sürdürebilir. Yeni bağlantıyı kullanması için o makinede
`agora down`, ardından `agora` çalıştırın; yerel hizmeti oturum açma hizmeti yönetiyorsa bunun
yerine o hizmeti yeniden başlatın. Geçici kurtarma denemesinde aynı sahte ajan bu yeniden başlatma
boyunca çalışmayı sürdürdü ve makine çevrimiçi oldu. Ajanlarınız için
[korumalı çalışma sınırlarını](keep-confined-agents-running.md) kontrol edin. Yedekten sonraki
değişiklikler, makineler sakladıklarını yeniden gönderene kadar eksik olabilir. Eski tarayıcı
sertifika güveni yeni yetkiliyi kapsamaz; oturum açmadan önce yeni parmak izini doğrulayın. Bir
makineyi başka birinin Agora’sına katmadan önce, makinenin sakladığı etkinlik geçmişini de
taşıdığını bilin. Bu geçmiş proje ve klasör adlarını, görev ve mesaj metinlerini ve onay
ayrıntılarını içerebilir. İçe aktarmadan sonra hazır kopya makinesinde `agora hub standby list` ve
`agora status` kontrol edin; izlemiyorsa kopyaya yeniden izin verip etkinleştirin. Sonraki
devralmaya güvenmeden önce sahibi olarak erişilebilir yeni adresi onaylayıp `agora hub record`
kontrol edin.

## Hub kaybolduğunda dışa aktarmadan kurtarma

[Hazır kopyanız](add-a-machine.md#if-you-lose-the-machine-running-your-agora) varsa onu başlatın.
Yoksa imzalı hub kaydı içeren güncel bir dışa aktarma ve eski hub çalışırken sahibi olarak oturum
açıp [terminaline güvendiğiniz](add-a-machine.md#sign-in-on-the-joined-machine) bir makine seçin.

1. Eski hub'ı kapatın. Yeni makinede hub durmuşken
   `agora hub takeover --from FILE --listen ADDRESS:PORT` çalıştırın. Onaylamadan önce eski hub
   adını, dışa aktarma tarihini, yeni adresleri ve yeniden katılması gereken makineleri kontrol
   edin.
   Ardından Agora'nızı bundan böyle bu makine mi çalıştırsın diye sorar. `e` bunu kaydeder, hub'ı
   başlatır ve bu makinenin kaydı izlemesini sağlar: 3. adımla sürdürün. Enter hayır demektir.
2. Üretilen imzalı kayıt dosyasını saklayın. Hayır dediyseniz 1. adımdaki adresle
   `agora hub run --listen ADDRESS:PORT` başlatın. Terminali açık tutun; kapanırsa hub durur.
   Yeniden başlatınca aynı komutu kullanın. Özel klasörde her seferinde `--hub-dir DIR` ekleyin.
   Yalnızca makine bu klasör ve adreste hub çalıştıracak şekilde yapılandırılmışsa `agora` tek
   başına yeterlidir. `--listen` veya `agora service install` makineye hub rolü vermez.
3. Başka terminalde `agora hub fingerprint` çalıştırın. Yeni makinede ve keşfedemeyen makinelerde
   **kayıt dosyasıyla** `agora node follow FILE` çalıştırın. Onaylamadan önce parmak izini
   karşılaştırın. Yerel hizmet durmuşsa `agora --ui none` ile başlatın. `agora status` ile
   bağlantıyı kontrol edin.

Eski makine geri gelip yeni hub'ı izlediğinde oradaki `agora`, eski hub artık başlatılmasın mı diye bir kez
sorar. `e` onu ayarlardan çıkarır; verileri kalır. İki durumda da eski hub hiçbir şeye hizmet vermez.

### Yalnızca son devralmadan önceki dışa aktarma kaldıysa

Yeni hub'ı zaten izleyen makineler bu dosyadan devralmayı izlemez. Komut bunu bildirir ve `--yes`
ile reddeder. Varsa yeni hub'ın dışa aktarmasını kullanın. O hub tümüyle kayıpsa:

1. Yukarıdaki devralmayı boş `--hub-dir FIRST` klasöründe yapın, ama hub'ı başlatmayın: kayıp hub'ı
   izleyen makineler reddeder.
2. `agora hub export NEWFILE --hub-dir FIRST` çalıştırın.
3. İkinci boş klasörde `agora hub takeover --from NEWFILE --listen ADDRESS:PORT --hub-dir SECOND`
   çalıştırıp istenen makine adını yazın.
4. `agora hub run --listen ADDRESS:PORT --hub-dir SECOND` ile başlatın.
   `agora hub fingerprint --hub-dir SECOND` ile parmak izini kontrol edip her makinede kayıt
   dosyasını izleyin.
5. Her makinenin yeni bir kodla [yeniden katılması](add-a-machine.md) gerekir. Eski dışa aktarmadan
   sonraki değişiklikler kaybolur.

## Hub ayarlarını terminalden kontrol etme

Bir ayarı değiştirmeden önce bu komutlarla bakın. Pencerede kurulu eklenti varken galeri boşsa hem
kurulu listeye hem kataloğa bakın.

| Kontrol | Komut | Bakılacak değer |
| --- | --- | --- |
| Ajanların görünürlüğü | `agora hub fleet status` | Ajanların kendi projeleri dışındakileri görüp göremediği |
| Diğer makinelerde yardımcılar | `agora hub remote-helpers status` | Başka makinede ajan başlatma isteği; her başlatma imzalı onay ister |
| Bildirimler | `agora hub notify` | Hedef sayısı ve yok sayılan satırlar; yalnızca test istediğinizde `agora hub notify --test` |
| Betik erişimi | `agora hub token list` | Belirteç dosyası ve oluşturulma zamanı; değeri gizli kalır |
| İzleme | `agora hub metrics-token list` | İzleme verileri için ayrı belirteçler |
| Kullanım maliyetleri | `agora hub prices show` | Fiyat kaynağı ve otomatik yenileme |
| Makine güncellemeleri | `agora hub releases list` | Hub'ın sakladığı sürümler |
| Kurulu eklentiler | `agora hub plugin list` | Eklentiler ve kimlikleri |
| Topluluk eklentileri | `agora hub plugins status` | Kataloğun etkinliği |
| Topluluk temaları | `agora hub themes status` | Kataloğun etkinliği |

Diske kaydedilmiş eklentiyi eklemeden önce [paketi kontrol edin](../manual/plugins.md).
PowerShell'de `agora plugin check 'D:\Team files\panel.json'` paketi yerel olarak denetler.
`agora hub plugin list`, kurulu eklentileri gösterir.
