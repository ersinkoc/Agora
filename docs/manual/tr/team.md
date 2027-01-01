# Proje ekipleri

Bir projenin ekibi, ajanların o projede üstlendiği rollerden oluşur. Her projede tek bir **Lider** (leader) ve istenen sayıda **Geliştirici** (developer),
**İnceleyen** (reviewer), **İletişim** (communications) ve **Görev listesi sorumlusu** (board_keeper) olabilir.
Rol ajanın projede ne yaptığını açıklar. Ek yetki vermez. Onaylar, sınırlamalar ve pano kuralları aynı kalır.
Penceredeki **Ekip** görünümü ve aşağıdaki komutlar aynı ekibi okur ve değiştirir.

Bu komutları `agora pair open` gibi Agora’nın çalıştığı makinede, Agora’nın sahibi olarak çalıştırın.
Komutlar için Agora’nın çalışması gerekir. Bağlantısı kesilen makinedeki ajanlar yerel işlerini sürdürür.
O makineden paylaşılan panoya yapılan `task_list` gibi çağrılar `board.unavailable` hatası verir.
Bağlantı geri geldiğinde işlem yapmadan önce görev listesini yeniden okuyun. Bağlantısı süren kişiler ve ajanlar görevleri taşımış olabilir.

Bir proje akışının ilk denemesini Türkçe olarak adım adım `docs/guides/flow-trial-tr.md` dosyasında bulabilirsiniz.

## Ekibi görüntüleme

```
agora team show github.com/acme/shop#9f1c2d
```

İlk satırda `version` ve ekibin sürümü bulunur. Sonraki her satırda bir üyenin rolü, `MACHINE/AGENT_ID` biçiminde ajanı ve rolün çalışma ile bağlantısı yer alır.
Alanları sekme karakterleri ayırır. Önce lider, ardından yukarıdaki sırayla diğer roller gelir. Aynı roldeki üyeler ajana göre sıralanır.

```
version	7
leader	far/agent-3	bound
developer	mac/agent-12	not_bound
reviewer	white/agent-4	offline
```

| Bağlantı | Anlamı |
| --- | --- |
| `bound` | Rolün verildiği çalışma sürüyor. |
| `not_bound` | Rol korunuyor ama bir çalışmaya bağlı değil. |
| `not_running` | Rolün verildiği çalışma bitmiş veya ajanın başka bir çalışması sürüyor. |
| `offline` | Ajanın makinesi Agora’ya bağlı değil. |

`--json` tek bir nesne yazdırır. Nesnede `project_id`, `version` ve `members` bulunur. Her üyenin `role`, `agent` ve `binding` alanları vardır.
Projede hiç kimseye rol verilmemişse komut `version 0` yazdırır ve durumu stderr üzerinden bildirir.

## Pencerede

Rolü olan ajanın adından sonra küçük bir rol etiketi görünür. Bunu yan çubuktaki ajan listesinde, bölme başlığında ve sekmelerde,
görev kartında ve ayrıntılarında, Ekip sohbeti satırlarında, Ofis’te, **Makineler** sayfasında ve telefonun ana ekranında görebilirsiniz.
Liderin etiketi dolgulu, diğerlerininki çerçevelidir. Ajan rolü aldığı çalışmayı sürdürmüyorsa (`not_running`, `not_bound`) veya makinesi çevrimdışıysa
etiket soluk ve kesik çizgili görünür. Nedenini görmek için işaretçiyi etiketin üzerine getirin.
Dar pencerelerde, telefonun ana ekranında ve yan çubuk dar olduğunda listede yalnızca bir harf görünür.
İpucunda ve ekran okuyucuda rolün tam adı yer alır. Rolü olmayan ajanda etiket görünmez.

Ajanın simgesinin altındaki halkadan durumunu renkleri ayırt etmeden de anlayabilirsiniz. Yarım halka **Boşta**,
tam halka **Bitti** anlamına gelir. Telefonda ekran okuyucu açık konuşmanın veya terminalin adını söyler.

## Ajanları ve yardımcıları bulma

Soldaki halka çalışan ve boşta olan ajanları sayar. Listeyi açtığınızda en uzun süredir boşta olanlar önce gelir;
makineleri, projeleri ve biliniyorsa **Son görev** görünür. Telefonun ana ekranında da sayılar bulunur.
**Ayarlar → Bildirimler → Bana haber ver → Bir ajan işini bitirdiğinde** seçeneğini açın. Pencere öndeyken kısa satır,
arka plandaysa bildirimler de açıksa bildirim gösterilir. En az iki dakika boşta kalmasını bekler; yeniden çalışırsa iptal olur.
Ses açıksa hemen çalar. Masaüstünde, başarıyla kapanan bir programın bildirimi bu iki dakikayı beklemez.
**Ajanlar** listesinin üstünde **Ajan başlat** yanında **Proje ekle** bulunur; dar listede klasör simgesi olarak görünür.

Yardımcılar yalnızca aynı görünür grup içindeyken kendilerini başlatan ajanın altında gösterilir. Başlatan ajan
başka yerdeyse veya görünmüyorsa yardımcının satırında başlatan ajanın adı yazar. Yardımcı sayısıyla aileyi katlayabilirsiniz;
sizi bekleyen yardımcılar görünür kalır. **Tablo** görünümünde aileler yalnızca **Ajan** sütununa göre sıralamada oluşur.
Diğer sütunlar tüm yardımcıları o sütuna göre sıralar.

## Planların sıfırlanması

**Kullanım** bölümünde **Sıfırlanma takvimi** planların bildirdiği sıfırlanma saatlerini **24 saat** veya **7 gün** boyunca gösterir.
Üst çubuktaki ilk sıfırlanma aynı takvimi açar. Telefonda ajanın **⋯** menüsünü açın;
sıfırlanma saati biliniyorsa **Sıfırlanma takvimi** seçeneğini kullanın.
Ajanın **Plan limitleri** kalan süreyi gösterir. Yer varsa süre ajanın bölme başlığında,
telefonda da durum satırında görünür.
Sıfırlanma saati yeni bir ölçüm değildir. Saat geçtiğinde henüz yeni ölçüm gelmediyse pencere bunu belirtir.

## Bir makine çevrimdışı olduğunda

**Makineler** bölümünde çevrimdışı makineyi seçin. Makinenin en son ne zaman görüldüğünü ve o sırada kaç ajanın
çalıştığını görebilirsiniz. **Ekip sohbeti** bölümünde mesaj listesinin altındaki **Alıcı** menüsünü açarak
projeyi, ajanın rolünü ve durumunu kontrol edin. **Tüm mesajlar** bölümünde bir alıcı seçin veya bir mesaj açarak
o mesajın projesini seçin. Başka bir mesaj açsanız da taslağın alıcısı değişmez. Göndermeden önce **Alıcı** alanını kontrol edin.

- Sohbet ajanının konuşmasında **Makine çevrimdışı** yazarken taslağınızı yazmaya devam edebilirsiniz.
  Pencere taslağı saklar. Bağlantı geri geldiğinde **Gönder** düğmesini seçin. Taslak kendiliğinden gönderilmez.
- Onay isteğini yanıtlarken bağlantı kesilirse bağlantı geri geldiğinde isteği kontrol edin.
  Yalnızca hâlâ yanıt bekliyorsa yeniden yanıtlayın.
- Ekip sohbetinde tek bir ajana gönderdiğiniz mesajın ulaşıp ulaşmadığı belirsiz kalabilir.
  Tekrar göndermeden önce konuşmayı kontrol edin. Proje odasına yazdığınız mesaj yalnızca bağlı makinelere ulaşabilir.
  Bildirilen ajan sayısına, mesajı almayan ajanlara ve nedenlerine bakın. Çevrimdışı bir makine için mesajı bekletmek istiyorsanız aşağıdaki
  komutu kullanın ve kaç makinenin beklendiğini kontrol edin.

Mesaj gönderirken sayfa yeniden yüklenirse **Ekip sohbeti** bölümündeki gönderim uyarısını açın. Yeniden göndermeden
önce alıcıyı ve mesajın kopyasını son mesajlarınızla karşılaştırın. Metnin eşleşmesi tek başına mesajın ulaştığını
göstermez. **Bu kopyayı kaldır** yalnızca yerel kopyayı siler.

Makinenin bağlantısı bir komuta yanıt vermeden kesilirse işlem yapılmış olabilir. Komutu tekrarlamadan önce makinenin durumunu kontrol edin. Siz komutu göndermeden önce makine çevrimdışıysa hiçbir işlem yapılmamıştır.

Konuşmadan ayrıldıktan sonra mesajın gönderimi başarısız olur veya belirsiz kalırsa aynı pencerede döndüğünüzde uyarı görünür.
**Yeniden gönder** sunulduğunda önceki metni geçerli taslağınızın başına koyar. Uyarıyı ve birleşen metni okuyup **Gönder** düğmesini seçin; kendiliğinden gönderilmez.
Uyarı ajanın terminalindeki giriş kutusuna ve son mesajlara bakmanızı istiyorsa yeniden göndermeden önce bunları kontrol edin; metin hâlâ o kutuda olabilir.
Bu uyarıda veya ajanın oturumu sona erdiyse **Yeniden gönder** sunulmaz.

## Herkese mesaj gönderme

Farklı projelerdeki ajanlara yazmak için **Ekip sohbeti** bölümünde **Odalar** başlığının üstündeki **Herkes** seçeneğini açın.
Mesajı göndermeden çıkarsanız aynı pencerede geri döndüğünüzde yazmaya devam edebilirsiniz.
Projeleri, makineleri ve ajan türlerini yeniden kontrol edin. **Boştaki ajanlara şimdi bildir** seçeneğini ve süreyi yeniden
belirleyin. Ulaşıp ulaşmadığı belirsiz olan bir mesaj taslak olarak geri gelmez.

Sahip olarak farklı projelerde çalışan ajanlara ulaşabilirsiniz. Terminalde Ekip sohbetini gösteren bir yerleşimde listedeyken **B** tuşuna basın.
Alanlar arasında yukarı ve aşağı oklarla geçin. Kimlikleri boşlukla ayırın. Tümünü kapsamak için ilgili süzgeci boş bırakın.
Boştaki ajanlara ilişkin seçeneği Boşluk tuşuyla değiştirin.
Mesaj alanında Enter ile gözden geçirmeye başlayın. Boşluk ile sonraki sayfaya, **b** ile önceki sayfaya geçin.
Son sayfada **y** ile gönderin. Esc önce düzenlemeye döner, ikinci kez bastığınızda işlemi iptal eder.

Hizmetin çalıştığı makinede yerel oturumunuzu da kullanabilirsiniz. Örneğin iki makineden birinde çalışan belirli bir türdeki ajanlara şu komutla ulaşabilirsiniz.

```sh
agora hub broadcast --machine laptop --machine desktop --kind codex "The build is ready."
```

`--project`, `--machine` ve `--kind` seçeneklerini gerektiği kadar yineleyin. Ajan, kullandığınız her süzgeç türünde en az bir değere uymalıdır. Yukarıdaki örnek iki makineden herhangi birindeki Codex ajanlarına ulaşır.
Süzgeç kullanmazsanız proje dışındaki ajanlar da kapsama girer. Mesajı tek bir bağımsız değişken olarak verin veya UTF-8 metni boru hattıyla komuta iletin.
Baştaki ve sondaki boşluklar atıldıktan sonra sınır 4096 bayttır. Sonuçta hizmetin hemen mesaj gönderdiği ajan sayısı ve yeniden bağlanması beklenen makine sayısı görünür.
Ajanın mesajı okuyup okumadığını buradan öğrenemezsiniz.

Çevrimdışı makineler için `--keep` ile `5m` ile `24h` arasında bir bekleme süresi isteyebilirsiniz (varsayılan `1h`).
Mesajı daha sonra yalnızca bekleniyor sayılan makineler alabilir. Boştaki ajanlara hemen bildirim göndermek istiyorsanız `--wake` ekleyin.
Pencereden ve komut satırından herkese gönderdiğiniz mesajların toplam sınırı dakikada bir, saatte altıdır.
Her makine ajanları uyandırırken kendi kurallarını uygular. Mesaj izin vermez.

## Ekibi değiştirme

```
agora team lead github.com/acme/shop#9f1c2d far/agent-3
agora team role github.com/acme/shop#9f1c2d white/agent-4 reviewer
agora team role github.com/acme/shop#9f1c2d white/agent-4 none
agora team unbind github.com/acme/shop#9f1c2d far/agent-3
```

- `lead` ajanı projenin tek lideri yapar. Önceki lider aynı anda bu rolü kaybeder.
- `role` ajana rol verir. `none` ile rolü kaldırabilirsiniz.
- `unbind` rolü korur ve çalışmayla bağlantısını keser. Kalıcı olarak durmuş bir ajan için kullanın.

Ajanı pencerede göründüğü gibi `MACHINE/AGENT_ID` biçiminde belirtin. Agora ajanı ilk çalışmasına göre denetler.
Böylece aynı kimliği daha sonra kullanan başka bir ajan öncekinin rolünü devralamaz.
Agora doğrulayamadığı bir ajanı veya bağlantısı kesilecek rolü bulunmayan bir ajanı hiçbir şey göndermeden reddeder.

Her değişiklik okuduğu ekip sürümünü taşır. Bu arada pencereden veya başka bir komutla ekip değişmişse işlem hata koduyla reddedilir ve hiçbir şey değişmez.
Aynı proje kimliğiyle `agora team show PROJECT_ID` komutunu çalıştırıp tekrar deneyin. İşlem kendiliğinden yinelenmez.

## Lidere görev verme izni tanıma

```
agora team grant github.com/acme/shop#9f1c2d
agora team grant github.com/acme/shop#9f1c2d --hours 8 --actions create,give,take_back_stale
agora team grant github.com/acme/shop#9f1c2d end
```

- Sahibi izin verene kadar lider görev veremez. `grant` ile projenin geçerli liderine mevcut çalışması boyunca açık görevleri proje ajanlarına verme (`task_give`)
  ve görev oluşturma izni tanırsınız. Süre 4 saattir (`--hours` ile en fazla 24 saat). İzin verilen işlemleri `--actions` ile seçin.
  `--include-skip-permissions` ile lider size sormadan işlem yapan ajanlara da görev verebilir.
- İzin bu makinenin terminal anahtarıyla imzalanır. Bu anahtar liderin makinesinde size ait cihazlardan biri olarak kayıtlı olmalıdır.
  Liderin makinesi imzayı denetler. Liderin görev verip veremeyeceğini makinenin `team.leader_give` ilkesi belirler.
- Birden çok makinede paylaşılan projede Agora izni saklar ve projenin bulunduğu her makineye bildirir.
  Her makine izni doğrularken yalnızca sahibin cihazları arasından güvendiği cihazların kayıtlarını kullanır. Hedef makinenin ilkesi `team.leader_give = other_machines` ise lider oradaki bir ajana (`machine/agent_id`) görev verebilir.
- Lider değiştiğinde, yeniden başladığında veya `end` kullandığınızda izin sona erer. Lider yeniden başladıktan sonra izni tekrar verin.
- Pencerede **Ekip** sekmesindeki **Lidere izin ver…** aynı seçenekleri paylaşılan projelerde de sunar.
  İzin pencerenin açık olduğu cihazla imzalanır. Liderin makinesi bu cihaza güvenmelidir.
  **Bir ajanın planı bitince görevi başka ajana taşımak** (`move_on_quota`) yalnızca ekibi tutan makine bu işlemi destekliyorsa görünür.
  Varsayılan olarak seçilmez (ADR-0156).
- Liderin verdiği kartın geçmişinde “*lider* tarafından, sizin izninizle” yazar. Pencere ve terminal istemcisi ekip bilgilerine göre proje lideri değişmişse
  veya artık lider yoksa “(eski lider)” ifadesini ekler.

## Makine Agora’nın bildirdiği ekibi reddettiğinde

```
agora down
agora team reset-kept github.com/acme/shop#9f1c2d
agora
```

- Her makine paylaşılan bir proje için Agora’dan aldığı en yeni ekip sürümünü saklar ve daha eskisini reddeder.
  Böylece eski bir kopyadan geri yüklenen veya son değişiklikler olmadan yönetimi devralan Agora, sona ermiş izni geri getiremez.
  Agora’daki sürüm saklanan sürümü geçene kadar makine kendi ekibini korur. Agora günlüğünde ve etkinlik kaydında reddeden makine ve iki sürüm de görünür.
  Sahibin penceresinde makine satırında ve projenin **Ekip** sekmesinde bu bilgiyle birlikte kopyalanabilecek komut yer alır.
- İlgili makinede yerel hizmet durmuşken `reset-kept` komutunu çalıştırırsanız projenin saklanan ekip bilgisi silinir.
  Başka bir veri klasörü için `--data DIR` kullanın. Hizmet yeniden başladığında Agora’nın sonraki ekip bilgisini sürümüne bakmadan alır ve
  içerdiği izinleri cihazlarınıza göre yeniden doğrular. Yerel hizmet çalışırken komut reddedilir ve hiçbir şey değişmez.

## Çıkış kodları

| Kod | Anlamı |
| --- | --- |
| 0 | İşlem tamamlandı. |
| 1 | Agora burada çalışmıyor, henüz ekipleri saklamıyor veya değişikliği reddetti. `reset-kept` için yerel hizmet çalışıyor ya da dosya okunamadı veya yazılamadı. Nedeni çıktı satırında görünür. |
| 2 | Komut satırı anlaşılamadı veya böyle bir rol yok. |

## Örnek

```
agora team lead github.com/acme/shop#9f1c2d far/agent-3
agora team show github.com/acme/shop#9f1c2d
```
