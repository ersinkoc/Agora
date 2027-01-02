# Tüm komutlar

Aşağıdaki kullanım satırları `agora --help` ile aynıdır; köşeli ayraçlar isteğe bağlı argümanları gösterir. Her madde, komutun çalışan Agora'yı değiştirip değiştirmediğini söyler. Kayıtlı dosyaları değiştiren komutlar sonraki açılışı etkileyebilir.

## Bu makineyi başlatın

Kurulumdan sonra yeni bir terminal açıp `agora --version` ile programı kontrol edin. Makineyi ayarlamak için
`agora` çalıştırın. Burada başlatmak için **1**’i seçin. Erişimi bu makineyle sınırlamak için Enter’a basın, diğer
makinelerin bağlanmasına izin vermek için Türkçe soruya `e` yanıtını verin. Tek başına çalışacak bir makine için
**2**’yi, mevcut bir Agora’ya katılmak için **3**’ü seçin. Sonucu `agora status` ile kontrol edin.

Pencerede **Ajan başlat** seçeneğini açın. **Makine** ve **Çalışma klasörü** seçin. **Bilinen klasörler** veya
**Göz at** ile bir klasör seçebilir ya da yolu yazıp **Bu klasörü kullan** düğmesine basabilirsiniz. Düğmede klasörün
adı da görünebilir. Güven onayı istenirse o makinedeki adımları izleyin. Onaylamadan önce parmak izini **Ayarlar** →
**Cihazlar ve güven** bölümündekiyle karşılaştırın. Kurulu bir ajan seçip **Başlat** düğmesine basın. İlk mesaj için
**Ajanları kabuk betikleriyle yönetme** bölümüne bakın.

`agora manual` konu özetlerini Türkçe gösterebilir. Komut satırında konuların tam metni İngilizcedir. Türkçe
sayfalar için **Ayarlar** → **Hakkında ve güncellemeler** → **Bu sürümün kılavuzunu aç** yolunu izleyin.
Sürüm sayfasından `manual-<sürüm>.zip` dosyasını indirip açın ve `tr/index.html` dosyasını tarayıcınızda açın.

- `agora [--ui tui|web|desktop|none [--save]] [--resume ask|auto [--save]] [--listen ADDR]` — Bu makinenin kayıtlı kurulumunu başlatır ve seçilen pencereyi açar; gerekirse Agora'yı çalıştırır.
- `agora web` — Tarayıcı penceresini açar; bu makinedeki Agora durmuşsa başlatır.
- `agora desktop` — Masaüstü penceresini açar; bu makinedeki Agora durmuşsa başlatır.
- `agora status [--data DIR]` — Bu makinedeki hizmetlerin ve bağlantının durumunu (otomatik devralma satırının hangi makineleri saydığı dahil: bu makine ve çalışan her yedek kopya) gösterir; çalışan Agora'yı değiştirmez.
- `agora down [--agents]` — Bu makinedeki Agora'yı durdurur; `--agents` verilirse ajanları da sonlandırır. Ajanları durdurmadan önce işlerini bitirmelerini veya kaydetmelerini isteyin.
- `agora service install|remove|status` — Bu makinede Agora'nın oturum açma hizmetini kurar, kaldırır veya denetler; kaldırma çalışan hizmeti durdurur.
- `agora confinement enable-namespaces [PROGRAM] | disable-namespaces | prepare-folder PATH [--undo] | forget-programs [--data DIR]` — Yerel koruma hazırlığını kurar, kaldırır veya denetler; çalışan ajanlara komut göndermez.
- `agora wing run [--socket PATH] [--manifests DIR] [--project PATH]... [--data DIR] [--worktrees DIR] [--resume auto] [--max-agents N]` — Bu makinenin ajan hizmetini önde çalıştırır ve çalıştığı sürece ajanları yönetir.
- `agora wing trust-alternates PATH [--untrust] [--data DIR] [--socket PATH]` — Yerel dosyalara güvenilen alternatif çalışma klasörü kökü ekler veya kökü kaldırır; ekleme sırasında çalışan ajanlarla çakışmayı denetler. Güveni değiştirmeden önce alternatif çalışma klasörünü inceleyin ve mevcut güven listesinin kopyasını saklayın.

## Ajanlar ve terminaller

- `agora agent start KIND [--cwd PATH] [--worktree] [--project NAME] [--name NAME] [--setting ID=VALUE]... [--option ID]... [--prompt TEXT] [--accept-project-id-change] [--socket PATH]` — Seçilen klasörde çalışan Agora üzerinden yeni bir ajan başlatır (ayrıntı: `agora manual scripting`).
- `agora project init [--cwd PATH] [--socket PATH]` — Seçilen klasörde proje kimliği oluşturur ve bunu çalışan Agora'ya bildirir.
- `agora agent stop AGENT_ID [--socket PATH]` — Çalışan Agora'nın geri kalanını durdurmadan adı verilen ajanı durdurur (ayrıntı: `agora manual scripting`).
- `agora agent prompt AGENT_ID TEXT... [--wait [--timeout SECS]] [--force] [--socket PATH]` — Çalışan ajana metin gönderir ve yanıtını bekleyebilir (ayrıntı: `agora manual scripting`).
- `agora agent wait AGENT_ID [--until working|blocked|idle|done|exited[,...]] [--timeout SECS] [--socket PATH]` — Adı verilen ajanın durumunu çalışan Agora üzerinden bekler; durumunu değiştirmez (ayrıntı: `agora manual scripting`).
- `agora events [--agent AGENT_ID] [--json] [--socket PATH]` — Çalışan Agora'daki olayları listeler ve JSON olarak yazabilir; olayları değiştirmez (ayrıntı: `agora manual scripting`).
- `agora agent pause --all|--project ID|--cancel PAUSE_ID [--minutes N] [--after-restart go-on|wait] [--yes] [--socket PATH]` — Yeniden başlatmadan önce bu makinenin veya bir projenin tüm ajanlarını duraklatır ya da bir duraklatmayı iptal eder (ayrıntı: `agora manual scripting`).
- `agora agent resume AGENT_ID [--again] [--socket PATH]` — Durmuş bir ajanı çalışan Agora üzerinden sürdürür; `--again` verilirse yeniden dener (ayrıntı: `agora manual scripting`).
- `agora agent resume --paused [--socket PATH]` — Diğer projelerdekiler dahil bu makinedeki tüm duraklatılmış ajanların sürdürülmesini ister (ayrıntı: `agora manual scripting`).
- `agora agent list [--socket PATH] [--data DIR]` — Çalışan Agora'daki veya seçilen kayıtlı verideki ajanları değiştirmeden listeler (ayrıntı: `agora manual scripting`).
- `agora agent standby AGENT_ID on|off | show [--data DIR]` — Ajanın yalnızca mevcut çalışması için mesaj bekleme kipini açar, kapatır veya durumunu gösterir. İsteği veri klasörü üzerinden çalışan Agora’ya iletir.
- `agora agent kinds [--socket PATH]` — Bu makinedeki kullanılabilir ajan türlerini çalışan Agora üzerinden değiştirmeden listeler.
- `agora agent explain KIND --file SCREEN [--size COLSxROWS] [--manifests DIR] [--data DIR]` — Kayıtlı bir terminal ekranının ajan türünün kurallarıyla nasıl eşleştiğini açıklar; çalışan Agora'ya bağlanmaz.
- `agora terminal attach AGENT_ID [--socket PATH]` — Bu terminali çalışan bir ajana bağlar; ajanın işini değiştirmez (ayrıntı: `agora manual scripting`).

## Agora'nızı yönetin

- `agora hub run [--listen ADDR] [--hub-dir DIR] [--name HOST]... [--web DIR] [--metrics] [--preview-ports FIRST-LAST]` — Paylaşılan hizmeti önde çalıştırır; bu Agora'yı makinelerine ve pencerelerine açar. Kısa süre dolu olan bir portu yeniden dener ve adres kullanımda kalırsa 74 çıkış koduyla biter (yalnızca `agora` ile yapılan ilk açılış sıradaki boş porta geçer).
- `agora hub code [--hub-dir DIR]` — Bu Agora'ya makine eklemek için on dakikalık kod oluşturur.
- `agora hub fingerprint [--hub-dir DIR]` — Bu Agora'nın sertifika parmak izini diskten okuyup yazdırır; çalışan Agora'yı değiştirmez.
- `agora hub ca [path] [--hub-dir DIR]` — Bu Agora'nın açık sertifikasını veya yolunu gösterir; çalışan Agora'yı değiştirmez.
- `agora hub token list | rotate [--hub-dir DIR]` — Betik erişim anahtarının nerede saklandığını gösterir veya değerini yazdırmadan yeniler. Yenilemeden önce eski anahtarı kullanan betikleri bulun ve onları güncellemeyi planlayın.
- `agora hub user add NAME [--role owner|member|viewer] | list | role ID ROLE | remove ID | login ID [--hub-dir DIR]` — Bu çalışan Agora'daki kişileri ve oturum açma kodlarını yönetir. Bir kişiyi kaldırmadan önce işlerini devredin ve başka bir sahip oturumunu koruyun.
- `agora hub user projects | grant|revoke ID MACHINE/PROJECT | grant|revoke ID MACHINE FOLDER [--hub-dir DIR]` — Bir kişinin çalışan Agora'da hangi projeleri açabileceğini gösterir veya değiştirir. Proje erişimini geri almadan önce kişinin tuttuğu görevleri aktarın.
- `agora hub broadcast [--project ID]… [--machine ID]… [--kind KIND]… [--wake] [--keep 1h] [--hub-dir DIR] [TEXT]` — Çalışan Agora üzerinden seçilen ajanlara bir duyuru gönderir veya ulaşacağı alıcıları gösterir.
- `agora hub fleet on|off|status [--hub-dir DIR]` — Bu çalışan Agora'da ajanların kendi projeleri dışındaki makineleri ve ajanları görüp göremeyeceğini ayarlar veya gösterir.
- `agora hub remote-helpers on|off|status [--hub-dir DIR]` — Bu çalışan Agora'da ajanların uzak yardımcı başlatıp başlatamayacağını ayarlar veya gösterir.
- `agora hub task-review enable PROJECT_ID [--hub-dir DIR]` — Bir projede biten görevlerin bir kişi tarafından incelenmesini açar (ayrıntı: `agora manual board`).
- `agora hub task-review notify-parent PROJECT_ID [--hub-dir DIR]` — Çalışan Agora'da bir projenin incelenen görevleri için üst ajana bildirimleri açar (ayrıntı: `agora manual board`).
- `agora hub plugin add FILE|list|remove ID [--hub-dir DIR]` — Bu Agora'nın pencerelerine sunulan eklentileri ekler, listeler veya kaldırır (ayrıntı: `agora manual plugins`).
- `agora hub audit export [--since MS] [--who ID] [--hub-dir DIR]` — Bu Agora'nın işlem kaydını kayıtlı veriden dışa aktarır; çalışan hizmeti değiştirmez.
- `agora hub audit verify [SEQ:HEX] [--allow-unlinked] [--hub-dir DIR]` — Kayıtlı işlem kaydının bütünlüğünü denetler; çalışan Agora'yı değiştirmez.
- `agora hub standby allow|withdraw MACHINE | list [--hub-dir DIR] | run | enable | disable [--delete-copy [--yes]]` — Bu Agora'nın yedek kopyasını yönetir: izinler, çalışma, silme. `disable --delete-copy` öncesinde `agora hub backup` çalıştırın ve yedek verinin ayrı bir kopyasını saklayın.
- `agora hub metrics-token create NAME [--expires DAYS] | list | revoke NAME [--hub-dir DIR]` — Bu Agora'nın ölçümlerini okumak için anahtar oluşturur, listeler veya iptal eder; oluşturma ve iptal erişimi değiştirir.
- `agora hub ssh install NAME [--yes] [--unsigned] [--release-url URL] [--hub-dir DIR]` — Bu Agora'nın programını SSH üzerinden adı verilen uzak makineye kurar; buradaki çalışan Agora yerine o makineyi değiştirir.
- `agora hub login [--hub-dir DIR]` — Bu Agora için kısa süreli oturum açma kodu oluşturur.
- `agora password set|clear|status [--hub-dir DIR]` — Bu Agora'nın ekran parolasını ayarlar, kaldırır veya denetler; ayarlama ve kaldırma etkin oturumları değiştirir. `set` veya `clear` sonrasında diğer makinelerden oturum açmış kişilere yeniden oturum açmalarını söyleyin.
- `agora remote tailscale [--serve] [--port N] | status | off [--hub-dir DIR]` — Çalışan Agora'ya Tailscale üzerinden erişimi açar, denetler veya kapatır.
- `agora remote proxy --trust-header NAME --host NAME... [--proxy-addr IP]... [--hub-dir DIR]` — Çalışan Agora'ya erişim için güvenilen bir ters vekil sunucu yapılandırır. Vekil sunucu başlığına güvenmeden önce Agora'ya doğrudan erişimi sınırlandırın ve başlığı yalnız yönettiğiniz vekil sunucunun ayarlamasına izin verin.
- `agora hub notify [--ntfy URL | --webhook URL | --test] [--hub-dir DIR]` — Bu Agora'nın bildirimleri nereye gönderdiğini gösterir veya değiştirir; deneme bildirimi de gönderebilir.
- `agora hub prices update [--url URL] | set MODEL INPUT OUTPUT [CACHE_READ [CACHE_WRITE]] | unset MODEL [--hub-dir DIR]` — Maliyet raporunda kullanılan model fiyatlarını günceller, ayarlar veya kaldırır.
  Ajan maliyeti ABD doları olarak bildirirse raporda bu tutar kullanılır. Aksi halde maliyet, model için belirlediğiniz fiyatla tahmin edilir.
  Fiyat belirlemediyseniz indirilen listedeki fiyat önceliklidir. Listede bulunmayan modeller için uygulamayla gelen bir fiyat varsa o kullanılır.
- `agora hub prices auto on [--url URL] | auto off | show [--hub-dir DIR]` — Bu Agora'daki otomatik model ücreti güncellemelerini gösterir veya değiştirir.
- `agora hub themes on|off|status | update [--url URL] [--hub-dir DIR]` — Ortak tema kataloğunu açar, kapatır, denetler veya bu Agora'nın pencereleri için günceller.
- `agora hub plugins on|off|status | update [--url URL] | key set FILE | install ID [--yes] | upgrade ID [--yes] [--hub-dir DIR]` — Ortak eklenti kataloğunu açar, kapatır, denetler veya günceller; anahtarlarını ve kurulu eklentilerini de yönetir.
- `agora hub ssh [add NAME DESTINATION [--port N]] [--hub-dir DIR]` — Bu Agora'ya SSH ile bağlı makineleri listeler veya yeni makine ekler.

## Yedekleme ve kurtarma

- `agora hub backup [FILE] [--keep N] [--hub-dir DIR]` — Bu Agora çalışırken veritabanının özel bir kopyasını kaydeder; canlı durumunu değiştirmez. Yedekle birlikte saklanacak iki sertifika dosyasını (`hub/ca.pem` ve `hub/ca.key`) belirtir ve yedek bu Agora'nın kendi klasöründeyse uyarır.
- `agora hub restore FILE [--hub-dir DIR]` — Bu Agora'nın durmuş veritabanını kayıtlı bir yedekle değiştirir; sonraki açılışta kullanacağı durumu değiştirir. Önce Agora çalışırken `agora hub backup` ile yedek alın; sonra `agora down` ile durdurup geri yükleyin. Yedeğin nereye kadar ulaştığını ve sonrasında açılan, üstlenilen ya da raporlanan görevlerin gittiğini söyler; yeni görev numaraları ileri atlar.
- `agora hub export FILE [--hub-dir DIR]` — Bu Agora'nın veritabanını taşımak için dışa aktarır; çalışan durumunu değiştirmez.
- `agora hub record [--takeover-off | --takeover MACHINE[,…] [--voter MACHINE[,…]] --days N [--yes]] [--hub-dir DIR]` — Bu Agora'nın ve makinelerinin dayandığı imzalı adresi ve devralma seçimlerini gösterir veya değiştirir.
- `agora hub takeover --from FILE [--listen ADDR] [--name N]... [--replace] [--yes --old-hub NAME] [--hub-dir DIR]` — Yeni makinede dışa aktarılmış kayıttan devralır; makinelerin hangi Agora'yı izleyeceğini değiştirir. Devralmadan önce eski durumu yedekleyin ve önceki hizmeti durdurun.
- `agora hub takeover --from-standby [--listen ADDR] [--name N]... [--yes --old-hub NAME [--max-behind-positions N] [--accept-unknown-lag]] [--hub-dir DIR]` — Yedek kopyadan devralır; makinelerin hangi Agora'yı izleyeceğini değiştirir. Devralmadan önce yakın tarihli bir yedeği saklayın ve önceki hizmetin artık yanıt veremeyeceğinden emin olun.
- `agora wing follow FILE [--yes --fingerprint FP] [--data DIR]` — Bu makinenin kayıtlı bağlantısını imzalı kayıtta adı verilen yeni Agora'ya taşır. Önce mevcut bağlantıyı saklayın ve yeni sertifikanın parmak izini ayrı bir kanaldan karşılaştırın.
- `agora hub import FILE [--replace] [--hub-dir DIR]` — Dışa aktarılmış veritabanını durmuş bir Agora'ya aktarır; sonraki açılışta kullanacağı durumu değiştirir. İçe aktarmadan önce hedef Agora'yı durdurun ve mevcut veritabanını yedekleyin.
- `agora hub machines [forget NAME | forget --old] [--refuse-return] [--yes] [--hub-dir DIR]` — Çalışan Agora'daki makineleri listeler veya unutur; `--refuse-return` unutulan makinenin yeniden bağlanmasını da engeller. `--refuse-return` öncesinde makinenin bağlantı bilgilerini saklayın ve gerekirse yeniden kaydetmeyi planlayın.
- `agora hub machines rename ID "Name" [--hub-dir DIR]   (an empty name shows the host name again)` — Bu Agora'daki bir makinenin görünen adını değiştirir; makinenin kendi adını değiştirmez.
- `agora hub folders [--machine ID] | forget --machine ID PATH [--yes] [--hub-dir DIR]` — Bu Agora'nın bildiği klasörleri listeler veya unutur.
- `agora hub devices [forget DEVICE_ID] [--hub-dir DIR]` — Cihazları listeler veya zaten iptal edilmiş bir cihazı bu Agora'nın listesinden kaldırır; cihazın iptali geçerli kalır.
- `agora hub releases add VERSION [--channel stable|preview] [--release-url URL] [--release-key FILE] | list | remove VERSION [--hub-dir DIR]` — Bu Agora'nın güncelleme için makinelerine sunduğu sürümleri ekler, listeler veya kaldırır.

## Kişiler, ekipler ve görevler

- `agora pair open [--minutes N] | close | status [--hub-dir DIR]` — Yeni bir cihazın bu Agora ile eşleşebileceği süreyi açar, kapatır veya denetler.
- `agora team show PROJECT_ID [--json] | lead PROJECT_ID MACHINE/AGENT_ID | role PROJECT_ID MACHINE/AGENT_ID ROLE | unbind PROJECT_ID MACHINE/AGENT_ID [--hub-dir DIR]` — Çalışan Agora'da bir projenin ekibindeki ajanları ve rolleri gösterir veya değiştirir (ayrıntı: `agora manual team`).
- `agora team grant PROJECT_ID [--hours N] [--actions ACTION,...] [--include-skip-permissions] | grant PROJECT_ID end [--hub-dir DIR]   (Defaults to create,give. You can also choose take_back_stale and move_on_quota. With move_on_quota the leader can hand a task to another project agent at a checkpoint when a plan runs out.)` — Bir projenin liderine belirli görev değişiklikleri için süreli izin verir veya izni bitirir (ayrıntı: `agora manual team`).
- `agora team reset-kept PROJECT_ID [--data DIR]` — Yerel hizmet durmuşken bu makinedeki bir projenin kayıtlı ekip kopyasını siler (ayrıntı: `agora manual team`). Silmeden önce yerel hizmeti durdurun ve kayıtlı ekip dosyasını kopyalayın.
- `agora quota project PROJECT_ID [--share on|off [--route ROUTE]... [--no-routes]] | group set MACHINE KIND GROUP [--account ID] | group clear MACHINE KIND [--account ID] [--hub-dir DIR]` — Bu Agora'da kullanım sınırlarının ve hesap gruplarının bir projeyle nasıl paylaşıldığını gösterir veya değiştirir.
- `agora quota show [--project PROJECT_ID] [--hub-dir DIR]` — Bir projenin plan sınırı yollarını veya sahibin makine gruplarını gösterir; Agora'yı değiştirmez.
- `agora task advice TASK_ID --project PROJECT_ID [--board MACHINE] [--kind KIND] [--role ROLE] [--hub-dir DIR]` — Bir görevin nereye gidebileceğini sıralar ve dışlanan seçenekleri gösterir; görevi taşımaz.
- `agora task checkpoint TASK_ID --project PROJECT_ID [--board MACHINE] [--hub-dir DIR]` — Bir görevin mevcut sahibini ve son devretme noktasını gösterir; çalışan Agora'yı değiştirmez.
- `agora task transfer TASK_ID --project PROJECT_ID --to MACHINE/AGENT_ID [--board MACHINE] [--id HEX --claim N] [--hub-dir DIR]` — Görevi, sahibinin kaydettiği devir noktasından aynı Agora’da çalışan başka bir ajana devreder.
- `agora task take-back TASK_ID --project PROJECT_ID [--board MACHINE] [--claim N] [--hub-dir DIR]` — Tutulan görevi açık listeye geri alır ve ajana durmasını söyler; çalışan Agora'yı değiştirir.

## Katılma ve bu makine

- `agora join [ADDRESS] [--id NAME] [--yes --fingerprint FP]... [--include-others] [--replace] [--data DIR]` — Bu makineyi var olan bir Agora'ya bağlar; bağlantı ve güven bilgilerini kaydeder.
- `agora wing enroll --hub URL --ca FILE|- --code CODE|- --id NAME [--yes --fingerprint FP]... [--include-others] [--replace]` — Kod ve sertifikayla bu makinenin yerel hizmetini var olan bir Agora'ya kaydeder.
- `agora panel` — Bu makinenin katıldığı Agora'ya yerel tarayıcı bağlantısı açar ve yerel portu kaydeder.
- `agora wing trust DEVICE_ID PUBLIC_KEY_HEX [--data DIR]` — Sahibinin bir cihaz anahtarını bu makinenin yerel güven listesine ekler; hangi onayları kabul edeceğini etkiler.
- `agora wing trust --from-hub [--yes --fingerprint FP]... [--include-others] [--replace] [--data DIR]` — Bu makineye sahibinin güvenilen cihazlarını çalışan Agora'dan önerir; onayladıklarınızı yerel olarak kaydeder.
- `agora wing untrust DEVICE_ID [--data DIR]` — Bu makinenin yerel güven listesinden bir cihaz anahtarını kaldırır; kabul ettiği onayları değiştirir.
- `agora wing typing ask | free | status [--data DIR]` — Pencereden bu makinenin ajanlarına yazmak için izin gerekip gerekmediğini gösterir veya değiştirir; çalışan Agora'nın okuduğu yerel kuralı günceller.
- `agora wing message-tools ask | allow | status [--data DIR]` — Bu makinedeki Claude Code ajanlarının, ajanlarınız arasındaki mesajları okuyup göndermeden önce sorup sormayacağını gösterir veya değiştirir; `allow` terminalde sizin onayınızı ister.
- `agora wing flow status | off | give | give_and_check [--data DIR]` — Akışların bu makinede görev atama ve denetim çalıştırma izinlerini gösterir veya değiştirir.
- `agora wing secret set NAME | list | remove NAME [--data DIR]` — Bu makinenin ajanları için gizli değerleri saklar veya kaldırır ya da yalnız adlarını listeler; değerler bu makinede kalır.
- `agora wing reset-buffer [--data DIR]` — Yerel hizmet durmuşken bu makinenin gönderilmemiş güncellemelerini ayırır. Önce yerel hizmeti durdurun ve gönderilmemiş güncellemelerin kopyasını saklayın.
- `agora wing account add KIND LABEL | list | use KIND ID|default | status ID | login ID | trust ID | remove ID [--data DIR] [--manifests DIR]` — Bu makinenin yerel dosyalarına ajan hesabı ekler, hesap seçer, denetler veya kaldırır. Hesapla oturum açar ya da hesabı güvenilir olarak işaretler.
- `agora history purge [--data DIR]` — Bu makinenin seçilen veri klasöründeki kayıtlı ajan sohbet geçmişini siler; çalışan ajan işlemlerini değiştirmez. Sohbet kayıtlarını silmeden önce gerekenleri dışa aktarın.
- `agora workspaces [--data DIR] [--worktrees DIR] [--socket PATH]` — Bu makinenin ajan çalışma alanlarını ve neden tutulduklarını listeler; çalışan Agora'yı değiştirmez.
- `agora workspaces clean [--older-than 7d] [--dry-run] [--data DIR] [--worktrees DIR] [--socket PATH]` — Saklanacak işi olmayan eski, kullanılmayan çalışma alanlarını kaldırır; `--dry-run` yalnızca gösterir. Önce `--dry-run` ile çalıştırın ve hâlâ gereken listelenmiş klasörleri kopyalayın.

## Pencereler, güncellemeler ve eklentiler

- `agora tui [--hub HOST:PORT --ca FILE --code CODE] [--hub-dir DIR]` — Çalışan Agora'ya terminal penceresi açar; ajanlarını değiştirmez.
- `agora update [--check] [--version X] [--release-url URL] [--release-key FILE] [--unsigned]` — İmzalı güncellemeyi denetler veya kurar. Yerel hizmet ve yedek kopya yeniden başladığında yeni programı kullanır.
- `agora adapter install NAME [--registry URL] [--root-key FILE] [--yes] [--manifests DIR] | update [NAME] [--manifests DIR] | list | remove NAME [--manifests DIR]` — Bu makinedeki ajan bağdaştırıcılarını kurar, günceller, listeler veya kaldırır; onları hemen çalıştırmaz.
- `agora agent install NAME --list FILE [--root-key HEX|FILE] [--go-back]` — Bu makineye imzalı listeden bir ajan programı kurar; programı başlatmaz.
- `agora agent source add FILE` — Bu makinenin ajan programı listesine kaynak ekler; çalışan Agora'ya bağlanmaz.
- `agora wing github forget ACTION [--data DIR] | connect [--project NAME|PATH] | disconnect [--project NAME|PATH] | post-commit [--data DIR]` — Projenin GitHub bağlantısını kurar veya keser. `post-commit` bu makinedeki yerel hizmetten yeni commit’lere bakmasını ister, GitHub’a hiçbir şey göndermez. `forget ACTION` sonucu bilinmeyen işlemin kaydını kaldırır; önce yerel hizmeti durdurun (ayrıntı: `agora manual github`).
- `agora plugin new ID [FOLDER] | check FOLDER|FILE | pack FOLDER [--out FILE] [--write-hashes] [--watch]` — Bu makinede eklenti oluşturur, denetler veya paketler; çalışan Agora'ya bağlanmaz (ayrıntı: `agora manual plugins`).
- `agora doctor [--data DIR] [--manifests DIR] [--socket PATH] [--hub-dir DIR] [--release-url URL]` — Bu makinenin kurulumunu ve bağlantılarını denetler; çalışan Agora'yı değiştirmez. Bozuk veya okunamayan `github.toml`, ajan kaydı ya da Agora sertifikasını, diğer kullanıcılara açık veri klasörünü ve anlaşılmayan politika satırlarını (değerlerini hiç yazmadan) belirtir.
- `agora manifests older [--json] [--manifests DIR] | set-aside KIND [--manifests DIR]` — Bu makinedeki, Agora'ya yerleşik olanlardan eski ajan tanımlarını listeler ya da birini yeni bir adla kenara koyar; böylece yerleşik olan kullanılır.
- `agora manual [TOPIC] [--json]` — Bir kılavuz konusunu veya konu listesini yazdırır; çalışan Agora'yı değiştirmez.

Yerel sürüm dosyalarını denetlerken `agora update --check` komutuna `--release-url` ile klasörün `file://` adresini,
`--version X.Y.Z` ile tam sürüm numarasını verin. Yerel klasör hangi sürümün en yeni olduğunu bildiremez.

`agora doctor` başka kullanıcıların ajanların çalışma kopyalarını içeren klasörü açabildiğini bildirirse belirtilen
yolun izinlerini kontrol edin. Agora o klasörde bir sonraki ajanı başlatırken erişimi kısıtlamayı dener. Uyarı sürerse
işletim sisteminiz için gösterilen adımları izleyin.

**Linux güncellemesini tamamlama.** `agora update` sürümü Linux güncelleyicisinin sırasına aldıysa ilerlemeyi `agora doctor`
ile izleyin. Güncelleyici kurulumdan sonra çalışan yerel hizmeti ve yedek kopyayı yeniden başlatmayı dener.

Komut elle kurulum istiyorsa önce yöneticinin ekrandaki kurulum komutunu çalıştırmasını isteyin. Ardından Agora’yı
çalıştıran hesapla, verilen `systemctl --user restart` komutunu hizmet adlarıyla birlikte eksiksiz çalıştırın. Yalnızca
yeniden başlatma komutu görünüyorsa kopya zaten kurulmuştur.

Terminalden güncelleme yaptıktan sonra hizmet başlayana veya yeniden bağlanıp durumunu gönderene kadar makine kartında
eski bilgiler görünebilir. Çalışan sürümü öğrenmek için o makinede `agora status` çalıştırın. Korumalı kopya hâlâ eski
sürümdeyse yalnızca yeniden başlatmak onu güncellemez. Kalan adımlar için `agora doctor` çalıştırın.

## Ajanlar veya Agora başlatır; elle çalıştırmanız gerekmez

- `agora open-url ADDRESS` — Ajanın bir adres açma isteğini çalışan Agora'ya iletir; bu yardımcı komutu ajan için Agora başlatır.
- `agora wing stdio [--socket PATH]` — Makine bağlantısını standart giriş ve çıkış üzerinden çalışan Agora'ya taşır; bağlantı araçları bu komutu başlatır.
- `agora mesh stdio --socket PATH` — Ajanın işbirliği bağlantısını standart giriş ve çıkış üzerinden çalışan Agora'ya taşır; ajanın aracı bu komutu başlatır.

## Örnek

`agora --help` komutları listeler; çalışan Agora'yı değiştirmez.
