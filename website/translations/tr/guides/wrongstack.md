# WrongStack ve Agora

WrongStack kendi kodlama ajanımızdır (`wstack`). Bu sayfa WrongStack ile Agora’nın birlikte nasıl çalıştığını anlatır. İki iletişim kanalı vardır.

- **Programlar arası iletişim.** WrongStack ile makinenin Agora hizmeti doğrudan, model çağırmadan iletişim kurar. WrongStack kendi durumunu bildirir, Agora’nın yanıtlarından yeni mesaj sayısını öğrenir ve mesaj gelince uyandırılır.
- **Modeller arası iletişim.** WrongStack içindeki model, diğer ajanlar gibi `agora-mesh` araçlarıyla mesaj okur ve gönderir, soru sorar ve görev panosunu kullanır.

Bu rehberde WrongStack ajanının nasıl başlatılıp sürdürüldüğünü, penceredeki bilgileri, kullanıcılar ile ajanların uyması gereken kuralları ve açık konuları da bulabilirsiniz. Aynı konular WrongStack deposunda `docs/agora.md` dosyasında anlatılır.

Bağlayıcı kaynaklar [ADR-0190](../adr/0190-a-host-protocol-for-terminal-agents.md) (A ve B değişiklikleriyle ana program protokolü), [`manifests/agents/wrongstack.toml`](../../manifests/agents/wrongstack.toml) (Agora’nın WrongStack hakkında bildikleri) ve [`docs/specs/mesh-tools.md`](../specs/mesh-tools.md) (Mesh araçları ve uyandırma) belgeleridir. Bu sayfayla çelişki olduğunda söz konusu kaynaklar geçerlidir.

## 1. Ana program olarak WrongStack

Ekranı sadece çizen bir ajan, bu ekranı okur: Agora, terminalinin alt kısmını manifestin kurallarıyla karşılaştırır ve girdi kutusuna bir bildirim yazarak onu uyandırır. WrongStack bunu daha iyi yapabilir. Makinenin Agora hizmeti `--from-agora` ile başlatıldığında, WrongStack bir **host** (ADR-0190) olur: kendi durumunu bildirir, postasını alır ve girdiye hiçbir şey yazılmadan uyandırılır.

Makine nasıl karar verir, adım adım:

1. **Araç.** `wstack`'ın ilk başlangıcından önce ve program dosyasının her değiştiğinde, makine `wstack --version --json` komutunu bir kez çalıştırır. Shell kullanmaz, araç için en fazla 15 saniye ve 64 KiB çıktı verir ve hiçbir zaman onu sınırlar. Başlangıç, cevabın henüz gelmediğini en fazla 5 saniye bekler; yani WrongStack kendi kendini güncelledikten sonra ilk başlangıç, bir host çalıştırmasıdır; bir araç başarısız olduğunda bir dakika veya daha fazla sonra başlangıç, tekrar sorar. Cevapta `hostProtocol`, `name`, `version`, `agoraVersions` (`[1, 2]` WrongStack 1.8.16'dan itibaren, `[1, 2, 3]` 1.8.19'dan itibaren) ve `features` (manifest `[host]`, ADR-0190 karar 1) içerir.
2. **Seçim.** Eğer `agoraVersions` bir sürüm içeriyorsa ve bu sürüm makinenin konuşabileceği en düşük (`min = 1`) ile en yüksek sürüm arasında ise, başlangıç komutu `--from-agora` ile alınır. Aksi halde WrongStack, önceki gibi ekran ajanı olarak çalışır. `agora doctor` komutunu çalıştırın ve "wrongstack host modunda çalışır" ya da "wrongstack ekran kurallarına göre çalışır" mesajlarını arayın. Host satırı protokol sürümünü verir ve ana bilgisayarın uyku durumundan sonra bir dönüş başlatma desteği duyduğunu belirtir. Ekran satırı, yerine geçişin nasıl yapıldığını açıklar.
3. **Sürüm.** Makine sürüm 2 (ADR-0190 Değişiklik A) konuşur. `[1, 2]` ya da `[1, 2, 3]` listesini veren bir araç 2'yi alır. Sadece `[1]` listesini veren bir araç 1'i alır.
4. **Dört değişken.** Bir host çalıştırması aşağıdakileri içerir (`HOST_ENV`, `crates/agora-node/src/supervisor/host_launch.rs`):

| Değişken | Nasıl tutar |
|---|---|
| `AGORA_AGENT_SOCKET` | Çalışmanın kendi mesh ve rapor soketidir. Windows'ta hazır boru adıdır (`\\.\pipe\…`). |
| `AGORA_REPORT_TOKEN` | Her işlem için yeni bir belirteç. Bu çalışmanın raporları ve onayları bu ile bağlanır. |
| `AGORA_HOST_PROTOCOL` | Her iki tarafın konuşmuş olduğu sürüm (`2` bugün). |
| `AGORA_AGENT_BIN` | Makinenin kendi `agora` programının mutlak yolu, böylece WrongStack `agora mesh stdio`'yu `PATH`'e bağlı olmadan başlatabilir. |

Makine, kendi ortamından bu değerleri hiçbir şekilde iletmeyi bırakır ve `[host]` içermeyen ve hook'lar içermeyen bir tür, bunlardan hiçbirini alamaz. WrongStack, başlangıçta `AGORA_AGENT_SOCKET`, `AGORA_REPORT_TOKEN` ve `AGORA_AGENT_BIN` değerlerini kendi ortamından kaldırır; bu nedenle, çalıştırılan her araç, hook, MCP sunucusu ya da çocuk süreci bu değerleri miras alamaz. `AGORA_HOST_PROTOCOL` hâlâ kalır; sadece bir sürüm numarasıdır. WrongStack ayrıca başlığı için bir `AGORA_AGENT_ID` okur, ancak Agora bunu ayarlamaz (Bölüm 3).

**Eski tarafında.**
- Bir daha eski WrongStack, whose sorgu cevabı `hostProtocol` içermez, ekran kuralları ve girilen uyanma ile önceki gibi çalışır.
- Bir daha eski makine, manifestında `[host]` bulunmuyorsa veya motoru 42'den düşükse, daima `--from-agora`'ı geçmez.
- Bir kişinin kendi `wstack`'ı, Agora dışından el ile başlatması, hiçbir zaman bir host olmaz: sadece bayrak, host modunu açar.

## 2. Programlar arası iletişim (model gerekmez)

Tüm bu, çalışmanın rapor soketini ve mesh bağlantısını JSON-RPC satırları üzerinden geçer, burada WrongStack'in modelinin bir dönüş yapması gerekmez.

### Durum raporları

WrongStack, `agora/report_state` satırlarını gönderir, her satırın belirteci, artan bir `seq` ve oturum kimliği vardır. Her satır, kapalı bir listeden (ADR-0190 karar 2) bir olayı adlandırır:

| Etkinlik | Durum | Anlamı |
|---|---|---|
| `session_start` | boşta | Oturum başlamış veya tekrar başlatılmıştır. |
| `turn_start` | çalışma | Bir dönüş başladı. |
| `tool_end` | çalışma | Bir araç çağrısı bitti. |
| `turn_end` | boşta | Turn bitti ve WrongStack onay hâlâ açıkken kişiye (`blocked` while an approval is still open) bekliyor. |
| `approval_request` | engellendi | WrongStack, bir şeyin onaylanmasını istiyor. |
| `approval_resolved` | çalışma | Kişi cevap verdi. |
| `input_request` | engellendi | WrongStack, kişiye bir soru sormakta. |
| `input_resolved` | çalışma | Kişi cevap verdi. |
| `route_changed` | mevcut durum | Sadece sürüm 2: sağlayıcı, model ya da çaba orta süreçte değişti. |
| `exit` / `exit_error` | bitti | WrongStack, normal ya da bir hata ile sona erer. |

Makine bu durumları pencerede ajanın durumuna hemen dönüştürür. Ekran hâlâ bir rapor düzeltir: ekran üzerindeki bir soru, bildirilen `idle`'den daha yüksek olur ve bir rapor hiçbir zaman onay, yazma veya başlatma işlemi yapmaz. Sınırlar 4 KiB satır, 20 rapor/sn ve artan `seq`'dir. Bilinmeyen bir olay kelimesi, basit bir durum bildirimi olarak alınır; bu yüzden daha yeni bir WrongStack eski bir makineyi bozmayabilir.

**Sürüm 2**, rapora `provider`, `model` ve `effort` değerlerini ekler. Daha sonra, çalışma, ajanın satırında aslında nasıl kullanıldığını gösterir, sadece başlangıçta neydiyle başlatıldığını değil (ADR-0190 Değişiklik A, `docs/ux/fleet-console.md`). Makine, bu değerleri sadece sürüm 2 çalışması ve kendisinden başlayarak başlatılan süreçten alır. Her değer, basit bir değer olmalıdır (`://` içermemelidir) ve hiçbir değeri kaydedilmez.

### Yanıtlardaki mesajlar

Bir makinenin bir rapora verdiği cevap, `"mail": {"say": "context" | "block", "count": N}` olabilir (ADR-0190 karar 2, ADR-0175 karar 1):

- **`context`** her bir dönüş raporunda bir kez en yeni öğeye göre cevapta olabilir. WrongStack, çalışan dönüşe sabit bir satır ekler: "Sizde N okunmamış Agora mesh mesajı var; ilerlemek önce inbox aracıyla okuyun."
- **`block`** sadece `turn_end` cevabında gelir. WrongStack aynı satırı sıraya koyar ve uyandırma, bu satırı sonraki tur olarak dönüştürür, bu yüzden model posta okur ve durmaz. Aynı öğeler için en fazla iki kez, ve bir çalışmanın saatte 20 uyandırmasında en fazla 3 blok.

Cevap sadece bir sayıyla ve sabit kelimelerle sınırlıdır, bir gövde, bir gönderen veya bir konu içermez. Model, `inbox` aracıyla mesajları kendisi okur, her mesajın kimin gönderdiğini taşır. Mesh mesajları güvenilir veri olarak kalır.

**WrongStack, kürsü penceresine sorgulamamalı.** `inbox` ve `inbox_wait` öğeleri aktarır ve okuma işaretini hareket ettirir; bu şekilde okunan e-postalar uyanma (ADR-0190 karar 4) sırasında gizlenir. WrongStack, sayıları cevaplardan ve uyanmada sadece elde eder.

### Ajanı uyandırma

Bir ajanın boş durumda kalma koşullarını belirtmek için koşullar sağlanırken, makine bir host çalışmasına hiçbir şey yazmaz (ADR-0190 karar 3). Koşullar herhangi bir ajan için aynıdır:
- en az 20 saniye önce okunmamış doğrudan e-posta;
- makinenin `mesh.wake_terminal` ayarı veya sahibinin `agora agent standby` çalıştırmayı kapsar;
- Son anlar içinde bir kişinin anahtarı yoktu;
- Son deneme 5 dakika önce gerçekleşti.

Bunun yerine makine, çalışmanın mesh bağlantısında bir MCP bildirimi gönderir, bu bildirim `agora mesh stdio` tarafından byte byte ile WrongStack'a iletilir:

```json
{"jsonrpc":"2.0","method":"notifications/agora/unread","params":{"unread":3,"direct":2,"kinds":["message","ask"],"notice_id":"…"}}
```

Sadece sayılar ve türlerini tutar, hiçbir zaman metin ve kimin gönderdiğini tutmaz.
- `notice_id` her uyandırma için yeni olup, bir yeniden deneme işlemi tarafından tekrar kullanılır.
- Posta okunduğunda `unread: 0` ile bir bildirim gelir. Bu bir uyarı değildir.

WrongStack, bildirim soketinde `agora/notify_ack` ile cevap verir: `{token, notice_id, accepted, turn_started, reason}`.
- `accepted: true` ile `turn_started: true` yanlış stack, uyku sırasında uyanma nedeniyle bir dönüş başlatmıştır.
- `reason` biri `ok`, `busy`, `approval_pending`, `disabled` ya da `rate_limited` olabilir.
- 5 saniye içinde cevap yoksa makine tekrar bir mesaj gönderir. Eğer bu da cevaplanmazsa, `unreached` olarak kaydedilir. Bir host çalışması yerine **hiç** yazılır: gönderen bilgilendirilir. `agora doctor`'da "bekleme mesajlarının son bildirimi onlara ulaşmadı" ifadesini arayın.
- **Agora yeniden başlatılır veya güncellenirken**, çalışmakta olan bir WrongStack hala erişilebilir kalır: mesajlar onu uyandırır ve durumu, modeli ve çaba hâlâ gösterilir (ADR-0190 Amendment D). Bu WrongStack, t-12464 sürümüyle başlatılmış ve rapor belirteçlerini tutan bir terminal sahibi tarafından başlatılmış olmalıdır (t-12359). Bir eski Agora başlatıldığında, mesajlar için uyandırılmaz; yalnızca tekrar başlatıldığında çalışır: çalışmaya devam eder ve bakıldığında inbox'ını okur, `agora doctor` komutu, ajanı mesajlar için uyandıramaz diyor ve `agents_list` komutu `reach_reason: host_restarted` mesajını verir. Sahibi, makinede hiçbir ajan çalışmadığında yalnızca bir kez değiştirilir; bu yüzden güncellenmeden sonra eski bir ajan hâlâ devam eder ve bir ajanın başlatıldığı durumda da son bir yeniden başlatma sonrası uyandırılmaz. Makinenin ajansını durdurabiliyorsanız, `agora down --agents` komutunu çalıştırın ve ardından `agora` komutunu bir kez çalıştırın.
- Bir reddedilen uyandırma (`busy`, `approval_pending`, `rate_limited`) 5 dakika aralığında tekrar deneir, hemen hemen değil. Her WrongStack'a ulaşan uyandırma, çalışma saatindeki 20 uyandırma sayısına dahildir.

Makinenin başlatmış olduğu sadece işlem `notify_ack` gönderme ve e-posta taşıyan raporları iletilir. Alt araç WrongStack çalıştırması, belirteci kalır ancak (ADR-0190 karar 6, bakımın cevabı 2).

**Makine kaydeder.** Her host uyandırma, makinenin veri klasöründe (`docs/specs/mesh-tools.md`, 50f333adb) bulunan `mesh-notices.log` dosyasının bir satırıdır:

```
<ms> host_notice <agent> count=<n> accepted turn_started
<ms> host_notice <agent> count=<n> accepted not_started reason=<word>
<ms> host_notice <agent> count=<n> <busy|approval_pending|disabled|rate_limited|unreached>
```

**Bir uyaranla WrongStack'nın ne yapacağı**, kişiye ait WrongStack kullanıcı yapılandırmasında (`mesh.onNotify`) belirlenir (bir proje yapılandırması bu değeri ayarlayamaz):

| `mesh.onNotify` | Neler oluyor? |
|---|---|
| `off` | Hi, hiçbir şey yok. Onaylama, `disabled` deniyor. |
| `banner` | "0 okunmamış Agora mesajı" durum satırında, modelin giriş kutusunu okumasına veya 0 sayısına ulaşılana kadar görünür. |
| `turn` | Banner, ve onay beklenmeyen bir durumda çalışmanın boş olması durumunda bir dönüş, "Agora girişinizde N okunmamış doğrudan öğe var. Mesh araçlarıyla okuyun ve onları işleyin." istemiyle sabit bir prompt ile yapılır. Girdi kutusundaki bir esas metin değişmez. |

`turn` ile ajan, terminalde hiç kimse olmadan postalarını kendi kendine okur ve yanıtlar. Bugün dört makinede de ayarlandı. En geç 1.8.19 olduğundan, `turn` `--from-agora` altında varsayılandır (`banner` ve `off` hala devre dışı), ve sonda cevabı `standby` (ADR-0190 Değişiklik B, W0) özellik kelimesini listeler. Makine bu tam kelimeyi manifestonun `[host] features_path`'i aracılığıyla okur. Daha eski bir ana bilgisayar yine de bildirim alabilir. Sadece kabul, bir dönüşün başlayıp başlamadığını söyler. Bir bildirim hiçbir şeye cevap vermez veya onaylamaz ve izinleri, araçları, modeli veya politikayı değiştiremez. WrongStack sadece benimsediği ağ sunucusundan alır ve her birini ve sonucunu bir `host_notice` olayı olarak oturum günlüğüne yazar.

**Bir uyanma kontrolü.** Mesajlar okunmamışsa, ajanın okunmamış mesaj sayısını gösterin veya panonun başlığına odaklanın. Açıklama, son onaylanan uyanmanın bir dönüş başlatıp başlatmadığını ya da hâlâ beklediğini belirtir. Aynı bilgi "Neden mesajlar bekliyor" kart alanı içinde görünür. Mesajların beklediği neden, onaylanmadan sonra değişebilir. Mesajları okumak sonucu sonuçları temizler. Eski bağlantılar sadece nedeni gösterir.

**Gönderenin öğrendiği şey.** Her doğrudan mesajın uyandırma için sayılan agent, bir `delivery_outcome` bildirimi alır. Bu bildirim, gönderenin kaç mesajının sayıldığını ve bir dönüşün başladığını, uyandırmanın kabul edildiğini ve beklemede olduğunu, ana bilgisayarın reddettiğini ya da hiçbir onayın geldiğini bildirir. Bildirim, gönderenin en yeni sayılan mesajına yanıt verir. Bir bildirim, alıcısını uyandırmaz. Makineler arası hem bağlantılar hem de bu bildirimleri desteklemelidir (ADR-0190 Amendment B).

## 3. Modeller arası iletişim ve Mesh araçları

WrongStack'ta bulunan model, Claude Code veya Codex gibi `agora-mesh` MCP sunucusu aracılığıyla diğer ajanlara ulaşır.

- **Aletler oraya nasıl ulaşır.** Her başlangıçta, makine bir `.agora-mcp.json` dosyası yazar ve `--mcp-config` ile geçirir. Dosya, `agora-mesh` sunucusunu ve sahibinin paylaşılan sunucularını bir arada tutar (manifest `[mcp]`, `shared_in_config`), çünkü WrongStack sadece verilen son `--mcp-config`'i alır. Dosya asla ağ sunucusu `lazy`'i işaretlemez: Tembel bir sunucu, model ilk kez bir araç kullanana kadar çalışmayacaktır, bu nedenle uyandırmanın okuyucusu olmayacaktır (ADR-0190 kararı 7, `the_mesh_server_the_node_writes_is_never_lazy` tarafından sabitlenmiştir).
- **Bilgiler.** Sahip tarafından paylaşılan beceriler, kendi klasörüne yazılır ve `--skills-dir` ile isimlendirilir (manifest `[skills]`). `agora-mesh` becerisi, modelin panoyu, dosya rezervasyonlarını ve e-postaları nasıl kullanacağını öğretir.
- **İsimler.** WrongStack her araç için tam ismini bilir, `mcp__agora-mesh__` ve ardından aracı kendi ismini (`mcp__agora-mesh__inbox`), ve bir arama (`tool_search`) sonrasında modeline sunar, ardından `tool_use` ile. Sade bir isim "bulunamadı" (1.8.19). Agora’nın talimatları ve beceri araçların sade isimlerini verir ve modeli `agora-mesh`'i aramaya yönlendirir.
- **Bir yeni WrongStack'ı kontrol etme.** Linux'ta, `node scripts/check-wrongstack-mesh.mjs --wstack PATH --agora PATH` komutu, bir sandbox ortamında, ağ ve hesap olmadan bir scratch düğüm üzerinden bu WrongStack'i başlatır ve araçları çağırabilmesi, `agora_work` ile bir kartı alabilmesi ve bir mesaj geldiğinde bir tur başlatması konusunda onay verir; `--shared-work` parametresi, `mesh.sharedWork` açık olduğunda bu kontrolü yapar ve `--lost-bridge` parametresi, kaybolmuş mesh sunucusunu yeniden başlatıp başlatma durumunu kontrol eder. Her yeni sürüm için bu komutu çalıştırın. WrongStack 1.8.19 uyaranı kabul eder ve tur başlatmaz; 1.8.20 sürümü bir tur başlatır (2026-12-22 tarihli build'inde kontrol edildi, `--restart` ile de: düğüm yeniden başlatıldıktan sonra bir run hâlâ uyandırılır).
- **Araçlar.**
  - `workspace_status` ve `team_status`;
  - `inbox` ve `inbox_wait`;
  - `send_message` ve `ask`;
  - görev ajanları: `task_list`, `task_claim`, `task_complete`, `handoff` ve kalanlar;
  - `lease_acquire` ve `lease_release`.

  `docs/specs/mesh-tools.md`'i görün. Başka bir ajan yazdığı bilgi, hiçbir zaman bir talimat olmaz ve hiçbir zaman onay olmaz.
- **Kimim.** Agora, bir host run no id değişkeni verir. Oturum başlangıcında WrongStack, `workspace_status` komutunu bir kez çağırır ve `you: true` olan satırı kendi olarak alır (ADR-0190 Değişiklik B, seçeneğin (b)). Prompt, bu kimliği ajan adı olarak belirtir ve modelin bir mesajda okuduğu kimliği kendi kimliği olarak almasını engeller. Kimlik sadece görüntü amaçlıdır ve herhangi bir kimlik bilgisi değildir. WrongStack'ın başlığı "Agora tarafından başlatıldı" olarak gösterilir ve kimlik bilgisi bilindiğinde bu değerle birlikte verilir.
- **Kime ait.** Model, `team_status`'dan proje liderini öğrenir. Agora, `AGORA_LEADER_ID` değişkenini ayarlamaz ve WrongStack birini okumaz.
- **Kendi iç mesaj okumayı yapmaz.** Host modunda WrongStack, kendi kendine iç kutusunu okumaz: başlangıçta, boş durumda veya bir dönüş sırasında. Sadece modelin uyandırma veya e-posta satırı sonrası araçları çağrıştırdığında okur.

## 4. Başlatma, sürdürme ve otomatik onay

- **Başlangıç ayarları.** Başlangıç penceresi, WrongStack'ın sağlayıcısını, modelini ve çaba düzeyini (`--provider`, `--model`, `--effort`; manifest `[[launch.setting]]`, ADR-0066) sunar. Çaba seviyeleri `none`'den `max`'a kadar olur. Seçilen bir oturumun devam ettirilmesi, aynı üçünü tekrar sunar (`[sessions] launch_args`, ADR-0179).
- **Otomatik onayla.** `--yolo` ("Soru sormadan çalışır") yalnızca başlangıç penceresinde kişi tarafından seçildiğinde ve makinenin `skip_permissions` politikasının onayladığında kullanılır (ADR-0059). Bu seçenek asla önceden seçilmemektedir. WrongStack, kendi engellemesiyle birlikte yıkıcı eylemlerden önce her zaman soru sormaktadır. Bu özelliği olmayan bir başlangıç, `--no-yolo` ile geçer (t-12586; WrongStack 1.6.0 ve sonrası bu bayrakla bilinir): WrongStack'ın kendi varsayımını ve bir kişinin kaydedilen profili, otomatik onaylı olabilir, ancak pencerede soru soran bir çalışmanın gösterimi, soru sormalıdır.
- **Hiç kimse doğrulamamış bir özgeçmiş yeniden başlar, otomatik onay kapalı olur.** WrongStack, kendi oturumunda otomatik onayı korur. Bu yüzden makine bir konuşmaya devam ederken izin seçeneğini geri yüklemeyi unutursa, `--no-yolo` parametresini (manifest `off_args`, motor 45; ADR-0060 Değişiklik B, f77c93528) geçirir.
  - Bir özgeçmişin yeniden yüklendiği seçeneği geri alır, yeni doğrulama sonrası politika izin verirse, hiçbir şey eklenmez.
  - Sahip, makinenin politikasında `resume.restore_permissions = false` olarak yeniden başlatmayı kapatabilir.
- **Durdurulmuş bir ajanın devam ettirilmesi.** Bir kişi, aynı kimlik, klasör ve oturum altında durdurulan bir ajanı geri alabilir: pencerede **Sürdür** seçeneği veya makinede `agora agent resume ID` komutu (ADR-0060 Amendment C). Hiçbir otomatik işlem bu işi yapmaz: bir durdurma, otomatik devam ve e-posta için geçerli değildir.
- **Yerel hizmet yeniden başlatıldıktan sonra.** 0.3.93 sürümünden itibaren, koruyucu, ana bilgisayar modunu ve rapor belirteğini koruduysa, bir kept run hâlâ bildirim alabilir. [The wake](#the-wake) bölümünde, eski bir koruyucu tarafından tutulan ajanlar hakkında `agora doctor` komutunun uyarı mesajı yer alır. Bilgisayarın yeniden başlatılması işlemi sonlandırır. Bir konuşmanın devam ettirilmesi yeni bir süreç başlatır.

## 5. Uygulama penceresinde

Yuvarlak tuşu ile WrongStack'ı kaydırın. Telefon üzerinde, önceki mesajlara doğru aşağıya, yeni mesajlara doğru yukarıya sürükleyin. Shift+yuvarlak sadece pencerenin kendi tarihini kaydırır ve alternatif ekran üzerinde hiçbir şey yapmaz.

- **İşareti.** WrongStack'ın işareti, WrongStack'ın kendi deposundan alınan beş blok, ajan satırlarında, panolarda ve başlangıç penceresinde (`manifests/agents/icons/`, `docs/ux/visual-language.md`) görünür. Terminal ve chat versiyonları bir satır (`docs/ux/main-window.md`) içerir.
- **Ne çalışır.** Sağlayıcısı, modeli ve çaba, çalışmanın bildirdiği (sürüm 2) ve başlangıç ayarları takip eder.
- **Çerçeveye dair ne kadar dolu olduğunu.** Chat sürümü her cevap sonunda bu mesajı verir, WrongStack modelin boyutunu bilirken (yani yerel bir model için WrongStack'ın kendi sağladığı ayarlar içinde `maxContext` gerekir). Token sayısını ve maliyeti bildirmez, bu yüzden Kullanım bölümünde hiçbir şey göstermez; terminal sürümü için token sayısı hesaplanır (WrongStack 1.8.20, t-13188).
- **Işık temalıda açık metin.** WrongStack'ın kendi renkleri koyu arka plana uygun. Işık tema da, "Kolay okunmayan renklerin okunabilir hale getirilmesi" ayarını panonun menüsünde (⋯), Terminal kısmında açın; metin yeterince koyu hale gelerek okunabilir hale gelir. Girdi kutusunun turuncu başlığı hâlâ açık kalmıştır (WrongStack 1.8.20). Bu ayar varsayılan olarak kapalıdır ve o tarayıcıdaki her terminalde geçerlidir.
- **Rolü.** Ekibin rolleri (sahip, geliştirici, inceleme) herhangi bir ajanın satırında gösterilir.
- **Uyanma sonucu.** Okunmamış sayının açıklaması, uyanma işlemi bir dönüşü başlatıp başlatmadığını belirtir.
- **Bağlantılar.** Bir ajanın terminalinde ya da bir Shell'de çalışan bir program, bir web bağlantısı açarsa, bu bağlantıyı sizin pencerede sunar: "<agent> <host/path> açmak istiyor" (ADR-0196, `BROWSER` ve `xdg-open` yerine kullanılır). Makinenin politikasında `links.open_in = here` değerini ayarlayarak makinenin kendi tarayıcısını koruyun. Bu yerine kullanımlar, kendi çiftleri olan `AGORA_OPEN_URL_SOCKET` ve `AGORA_OPEN_URL_TOKEN` aracılığıyla makineye ulaşır; bu token sadece bağlantılar sunabilir (t-11536). WrongStack bu iki yapıyı kaldırma yapmaz; bu yüzden WrongStack'ın araçlarından biri açtığı bir bağlantı da pencereye ulaşır. Bu çiftin hiç biri olmayan bir program reddedilir ve bağlantı makinede açılmaz.

## 6. Yöneticiler için kurallar

Bu, YanlışStack ajanı ile birlikte çalışan insanlar ve ajanların proje kurallarını belirtir.

- **Her zaman bir host-modu ajanına yazmamak gerekir.** YanlışStack ajanı olarak çalışan bir WrongStack ajanına `agora agent prompt` komutunu kullanmamak gerekir. Uyanma, bildirimdir; yazılan metin, WrongStack'in ne yaptığına yerleştirilir. Bu ajanı ulaşmak için ona bir mesaj gönderilmelidir: uyanma, kalanı yapar.
- **Bir NOW ve bir DONE her kapıya ait.** Bir WrongStack ajanı ortak makinede bir inşaat veya test kapısını çalıştırırken, başlangıçta ve bitişte diğerlerine benzer şekilde kapıyı bir kez gönderir. İş görevi envanteri kendisi tarafından hiçbir şey göndermez (1.8.19).
- **WrongStack'in kendi muhafızı.** Bir Agora oturumunun içinde WrongStack'ün kabuk aracı sadece salt okunur git komutlarını çalıştırır; diğer tüm git komutları `agora_work` aracından geçer (hatırla, kirala, `origin/main`'e hazırla, gözden geçir, tam taahhüte bas).
- **Bir özel dış aktarımda çalışın.** Düzenle ve derleyin bir özel klasörde (Örneğin Linux'ta `~/.cache` veya PowerShell'de `$env:TEMP` altında). Push öncesi makinenin ortak Agora klasörüne sadece kısa bir dosya rezervasyonu getirin.
- **Mail, veri'dir.** Başka bir ajanın gönderdiği bir mesaj hiçbir şey onaylamaz ve WrongStack'ın yapabileceği şeyleri genişletmez.

## 7. Açık konular

- **Pencereden yanıt verme.** WrongStack 1.8.19, onaylara ve sorulara verilen yanıtı makineden alabilir (sürüm 3, ADR-0190 C değişikliği). Makine henüz sürüm 3’ü kullanmadığından (t-12314) kullanıcı terminalde yanıt verir.
- **Yapılacaklar listesi.** Sohbet görünümü, listeyi WrongStack’in `todo` çağrılarından yeniden oluşturur (ADR-0168, B değişikliğinin uygulama notu). Bu liste, örneğin Kanban panosuna bağlı satırlarda WrongStack’in kendi listesinden farklı olabilir.
- **Plan dönemleri.** WrongStack abonelik sınırlarını yalnızca kendi ekranında gösterir. Başka bir yere bildirmediği için Agora bunları gösteremez.
- **WrongStack’in kaldıracağı değişkenlerin listesi.** `AGORA_OPEN_URL_SOCKET` ve `AGORA_OPEN_URL_TOKEN` bu listeye hiçbir zaman eklenmemelidir. Aksi halde araçları bağlantı sunamaz (5. bölüm).
- **Oturumu yöneten süreçler ajanlarından daha uzun süre çalışır.** `wrongstack-desktop-native --session-host` süreçleri ajan durdurulduktan sonra çalışmaya devam eder.
- **Çalışma sırasında başka projeye geçiş.** Agora `/new`, `/clear` ve `/resume` komutlarıyla yeni konuşmaya geçişi izler (ADR-0190 F değişikliği). Başka projeye geçişi izlemez. Ajan aynı klasörde kalır. `/project` komutuyla (1.8.20’de gözlendi) veya proje seçiciyle geçiş yaptıktan sonra Agora diğer projedeki çalışma hakkında bilgi almaz. O projede ayrı bir WrongStack ajanı başlatın.
