# 0190. Terminal ajanları için ana program protokolü
Durum: Kabul edildi 2026-12-18 (bakım görevlisi, agent-224 tarafından iletilmiş: "hepsine önerdiklerin ile evet"; dört soru, önerilen şekilde)
[ADR-0200](0200-needs-you-answers-a-terminal-agents-question-in-place.md) (2026-12-21): Bir pencereden terminal ajanının sorusunu cevaplamak; katman C, ana bilgisayar olaylarını soru ile birlikte taşımak ve cevabı almak için izin verir.
Tarih: 2026-12-18
Görev: t-10407

Önerilen (ve aynı gün kabul edilen, durum için bakın) blackview/agent-249 tarafından proje lideri (agent-224) için, liderin WrongStack geliştiriciyle yaptığı konuşmalar ve bakımın relay'ı (aşağıdaki WrongStack tarafındaki kaynak) ile yapılmıştır. Bakım kişi, 2026-12-18 tarihinde önerilen cevaplarla kabul etti (bu kaydın sonu). 0.3.85 etiketiyle birlikte inşa işlemi başlar. Bu kayıttan schema değişikliği gelmez.

[ADR-0118](0118-a-terminal-agent-can-report-its-own-state-through-its-mesh-socket.md)'e (bir terminal ajanın kendi mesh soketinden kendi durumunu bildirmesi) , [ADR-0147](0147-an-idle-agent-is-told-when-messages-wait-for-it.md)'ye (dolaylı bir ajanın mesajların beklemesini bildirmesi), [ADR-0158](0158-only-an-agents-own-processes-speak-on-its-mesh-socket.md)'e (sadece ajanın kendi süreçlerinin soket üzerinde konuşması) ve [ADR-0175](0175-every-agent-stays-on-the-mesh.md)'e (her ajanın kendi yoluyla mesajlara ulaşması) dayanır. Genişlettiği spec bölümleri: [`mesh-tools.md`](../specs/mesh-tools.md) "Bir terminal ajanın kendi durumunu bildirmesi (ADR-0118)" ve "Dolaylı bir ajanın mesajların beklemesini bildirmesi (ADR-0147)"; [`agent-manifest.md`](../specs/agent-manifest.md).

## Bağlam

Bugün üç yoldan bir terminal ajanına ulaşılıyor, her yol, Agora’ya ilişkin bilgiye sahip olmayan bir araç etrafında kurulmuş:

- **eyalet**'i, tür kurallarına göre ekrandan okunur veya düğümün aracın kendi ayarları dosyasına yazdığı kancalarla bildirilir (yalnızca `[hooks]`, Claude Code ve Codex);
- bu **mail**, aynı hook'lar aracılığıyla (ADR-0175 karar 1: bir tur sırasında bir bağlam satırı, sonunda bloke edilmiş durum), ya da başka bir tür için de giriş kutusuna yazılan metinle (yazılan uyandırma, ADR-0167 Değişiklik A, ADR-0147);
- Onun **mesh araçları** MCP sunucusundan gelir ve düğüm tarafından eklenebilir (`[mcp]`).

WrongStack, hook sistemi yoktur ve düğüm, ekran üzerinde yer alır. Kullanıcı girdisi, tek satırı okur; bildirim genellikle ekranın boyutuna uymaz ve her sürümde ekran değişebilir. WrongStack geliştiricisi diğer yarısını da oluşturdu: `--from-agora` ile başlatıldığında araç, bir **host** olarak çalışır. Kendi yaşam döngüsünü agent'in rapor soketine bildirir, MCP bildirimi olarak uyandırma alır ve onaylar; hangi protokol sürümünü kullandığını belirtir (`wstack --version --json` komutu `hostProtocol` adıyla protokol sürümünü isimler). Host modu sadece bu bayrakla başlar; el ile `wstack` çalıştırılan bir kullanıcı, hiçbir değişiklik göremez. Bakıcı'nın yönlendirici, bu tarafın kaynağıdır.

Bu kayıt düğümün yarısıdır: düğümün bu aracı istemesi, göndermesi, kabul etmesi ve her iki tarafın da daha eski olması durumunda ne olacağını belirtir. Protokol **genel**dir: bunu konuşabilen her araç bir host'tur (bir manifest bunu söyler); WrongStack ilk örnektir.

## Karar

### 1. Manifestteki `[host]` bölümü ana program modunu açar, düğüm aracın bildirdiklerini denetler

```toml
[host]
args = ["--from-agora"]                 # added to the launch command
probe = ["--version", "--json"]         # run once; its JSON answer must hold hostProtocol.version
version_path = "hostProtocol.version"   # dotted path in the probe's JSON: the tool's own host protocol version
versions_path = "hostProtocol.agoraVersions"  # dotted path to the list of Agora protocol versions the tool can speak, e.g. [1, 2]
min = 1                                 # the lowest protocol version the node will host
```

- `min_engine` 42 (39 bu kaydın yazıldığında; yapım notunu görün). Bir motor bölümün bilinmediğini reddeder ve motorunun üstünde herhangi bir bölümün reddedildiğini reddeder, bu nedenle eski bir düğüm onu yarım okumaz.
- **Araç.** İlk başlatma sırasında (ve program dosyasının yolu, boyutu ve değiştirme zamanı değiştiğinde) düğüm, `[update]` (ADR-0166) için versiyon komutunu çalıştırdığı gibi, türün kendi programını bir kez çalıştırır: yukarıdaki sabit argv, shell yok, düğüm ortamı ajan değişkenlerinden çıkarılmıştır, en fazla 3 saniye ve 64 KiB çıktı, hiçbir zaman sınırlandırılmaz (bu, aracı kendi `--version` komutudur). Cevap bellekte saklanır. `version_path`'de bir tamsayı ve `versions_path`'de tamsayı listesi olan bir JSON nesnesi dışında her şey "host değil". `wstack --version --json` şimdi `hostProtocol.agoraVersions: [1, 2]` gösterir.
- **Eğer araç listesinde `min`'den en yüksek versiyeye kadar en az bir versiyon varsa**, düğüm `args`'ı başlatma komutuna ekler ve anahtarın host değişkenlerine sahip olur (karar 5). **Aksi halde** (daha eski bir araç, başarısız bir sorgu, zaman aşımı) host modunda hiçbir şey olmaz ve türün bugün olduğu gibi çalışır: ekran kuralları, yazılan uyandırma. Düğüm `agora doctor`'da hangisini seçtiğini belirtir (`host-protocol`: tür, araç tarafından bildirilen versiyon, `host` ya da `screen`).
- Bir **kişinin kendi** `wstack`, düğümün yokluğuyla asla ana bilgisayar modunda başlatılmaz: bayrak sadece bu bölümden gelir ve araç ana bilgisayar moduna yalnızca bayrakla başlar.

### 2. Ana programın raporları ve mesaj taşıyan raporlar

Ana program, ADR-0118'in rapor satırını formda değişmeden gönderir (`agora/report_state`, kendi bağlantısının ilk satırı, Token, `seq`, `session_id`), ile `event` Bu kapalı listeden (Kelimeler `A-Za-z0-9_`):

| `event` | `state` | Anlamı |
|---|---|---|
| `session_start` | `idle` | Oturum başladı veya sürdürüldü. `session_id` taşır. Claude Code’da olduğu gibi `resume` ve `clear` için ADR-0118 B değişikliğindeki kurallar geçerlidir. |
| `turn_start` | `working` | Bir tur başladı. |
| `tool_end` | `working` | Araç çağrısı tamamlandı. Aşağıda açıklandığı gibi mesaj iletilebilir. |
| `turn_end` | `idle` | Tur bitti ve ana program kullanıcıyı beklemeye geçiyor. Aşağıda anlatıldığı gibi mesajlar bunu engelleyebilir. |
| `approval_request` | `blocked` | Araç kullanıcıdan bir işlem için onay istiyor. |
| `approval_resolved` | `working` | Kullanıcı yanıt verdi. |
| `input_request` | `blocked` | Araç kullanıcıya soru soruyor. |
| `input_resolved` | `working` | Kullanıcı yanıt verdi. |
| `route_changed` | Geçerli durum | Çalışma sırasında sağlayıcı, model veya çaba düzeyi değişti. Rapor yalnızca çalışmanın mevcut durumunu taşır. Yalnızca sürüm 2 için geçerlidir. Ana program bu olayı sadece `AGORA_HOST_PROTOCOL >= 2` ise gönderir. Daha eski sürümlerde göndermez. Alanlar 8. kararda açıklanır. |
| `exit` | `done` | Ana program normal biçimde sonlandı. |
| `exit_error` | `done` | Ana program hatayla sonlandı. Düğüm sürecin çıkış durumunu yine kendisi okur. Rapordan hata metni veya kodu almaz. |

Bilinmeyen bir `event` kelimesi, olay anlamına sahip olmaksızın basit bir durum raporu olarak kabul edilir (bu nedenle yeni bir araçta bulunan ek olay, eski bir düğümü bozmayacaktır), ve `agora doctor` içinde sayılır. ADR-0118 kararının 4. maddesi değişmemiştir: bir rapor hemen uygulanır ve ekran bu değişikliği düzeltir; ekran üzerindeki bir soru, bildirilen `idle`'i değiştirir; bir rapor hiçbir zaman onay, tür veya gönderme yapmaz. Sınırlar değişmemiştir: satırda 4 KiB, saniyede 20 rapor, `seq` artar.

**Mail cevapları.** Bir raporun cevabı `"mail": {"say": "context" | "block", "count": N}`'yi tam olarak ADR-0175 olarak taşıyabilir. karar 1: `context`, bir dönüş (`turn_start`, `tool_end`) **herhangi** raporuna cevap olarak gelebilir, en yeni öğe başına bir kez; `block` sadece `turn_end`'ye verilen cevapta, en fazla 3'te bir satırda, aynı öğeler için asla iki kez, koşunun 20 saati ve `mesh.wake_terminal`'ü (aşağıdaki karar 3) uyandırır. Asla bir gövde, gönderen, konu veya öğe numarası: Ana program, modelin önüne kendi sabit kelimelerini koyar ve model, kanıtlarıyla `inbox` aracı aracılığıyla bedenleri okur (mesh mesajları güvenilmez veriler olarak kalır). ADR-0175'ün `stop_hook_active` ve `stand` bölümleri geçerli değildir: bir konakçının döngü yapabilen kancası yoktur ve ayakta durma kararının ardından 3.

### 3. Uyandırma bildirimi, alındı onayı ve yazarak uyandırma bütçesi

Host modunda bir çalışma için düğüm **bilgi göndermez**. ADR-0147'ye göre bir ajanın durdurulması koşullarını (aynı okunmamış kural, aynı 20 saniye yaşı, aynı onay `mesh.wake_terminal` ve `agora agent standby`, aynı "kişinin burada olduğunu" sessiz zamanı, aynı 5 dakika aralığı) karşılayan durumlarda, düğüm çalışmanın mesh bağlantısında gönderir, böylece `agora mesh stdio` aracı MCP istemcisi tarafından byte olarak taşınır (geçiş, düğümün satırlarını yorumlamaz):

```json
{"jsonrpc":"2.0","method":"notifications/agora/unread","params":{"unread":3,"direct":2,"kinds":["message","ask"],"from":"agent-7","notice_id":"…"}}
```

- `unread` ve `direct` sayıdır (ADR-0147'ye ait unread; `direct`, kanal gönderisi olmayan kısmı ifade eder). `kinds`, bunlardan oluşan sıralanmış öğe türlerinin kümesidir (`message`, `ask`, `reply`, `handoff`, `task_accepted`). **Sayılar ve kelimeler sadece, hiçbir metin olmaz.** `from` isteğe bağlıdır; Soru 1'e bakın.
- `notice_id` her bildirim için düğüm tarafından yeni olup, **bir yeniden deneme bunu tekrar kullanır**, bu yüzden ana makine, bir tekrarı yeni bir uyandırma ile ayırt edebilir.
- `unread: 0` ile bir bildirim, okuma işareti yakaladığında (ajan postasını okuduğunda) bir kez gönderilir, böylece ana program gösterdiği şeyi düşürebilir. Bu bir uyandırma değildir ve hiçbir bütçeye mal olmaz.
- **Onaylama**, rapor soketi üzerinde kendi isteği olarak (rapor gibi yeni bir bağlantı, belirteç önce, `initialize` yok): `agora/notify_ack` ile `{token, notice_id, accepted, turn_started, reason}` biçiminde gönderilir. `reason`, `ok`, `busy`, `approval_pending`, `disabled`, `rate_limited` olabilir. `accepted: true` ve `turn_started: true` ise ana bilgisayarın bu nedenle bir döngü başlatmış olduğunu gösterir. Düğüm, `mesh-notices.log` dosyasında `host_notice <agent> count=<n> <accepted|reason>` şeklinde sonuçları kaydeder (t-11064: `accepted turn_started` veya `accepted not_started reason=<word>`, docs/specs/mesh-tools.md) ve `{"accepted": true}` cevabını verir (ya da bir `notice_id`'nin eski olması, yanlış belirteç ya da ajan dışındaki bir ortak için `agent.report_refused` döner).
- **5 s içinde hiçbir onay "ulaşılmadı"**: düğüm bir kez daha gönderir (aynı `notice_id`) ve bu kabul edilmezse, `unreached` kaydeder ve öğeyi Bir sonraki rota (yazılı uyandırma, bir konak modu çalışması için kullanılan **değil**'dir: cevap veremeyen bir konak yazılmaz; gönderene erişilemeyen herhangi bir öğe, ADR-0175 kararı 6) olduğu söylenir.
- **Bütçe, tiplenmiş uyanışın.** Gönderilen (kabul edilen veya edilmeyen) bir uyanış, posta bloklarıyla paylaşılan ve `mesh.wake_terminal`'nin ADR-0175 kararı 4'ün dediği gibi (`off` hiçbir şey göndermez; `leader` sadece bağlı liderin öğelerini sayar; `any` her doğrudan öğe). `busy`, `approval_pending` ve `rate_limited` aynı anda yeniden denenmez: bir sonraki deneme 5 dakikalık boşluğu takip eder. Sahibinin diğer anahtarları (`mesh.tell_idle`, `agora agent standby ID off`) burada aynı anlama gelir.

### 4. Gelen kutusunu okumak okuma işaretini ilerletir, ana program bunu yoklama için kullanmamalıdır

`inbox` ve `inbox_wait` öğeleri verir ve çalışmanın okunma işaretini (ADR-0147) hareket ettirir. Bir host bu fonksiyonlara çağrı yaparak *posta var mı* diye sorgulamak isterse, postayı okunmuş olarak işaretler ve okunmamış kural ve uyandırma ile gizler. Bu nedenle, bir host modunda çalışan bir çalışmanın sayısını yalnızca bildirimlerden ve `mail` cevaplarından öğrenir; modeli veya kişisini posta isteyen durumlarda `inbox`'a çağrı yapar, bugün olduğu gibi. (`agent-1`-tarzı bekleme `inbox_wait` tarafından bir tur içinde hâlâ çalışır: bu, modelin soruyu sorması değil, host'un sorgulaması olduğu anlamına gelir.)

### 5. Windows dahil çalışma ortamı

Bir host-modu çalıştırma için düğüm, ADR-0118 verilerini verir ve `AGORA_AGENT_SOCKET`, `AGORA_REPORT_TOKEN` (her işlem için yeni bir belirteç) gibi hook'lar ve iki daha fazla değişken sunar.

- `AGORA_HOST_PROTOCOL`: düğümün konuşabileceği en yüksek sürüm, araçta bulunan `agoraVersions` içinde de yer alır (karar 8); araç tam olarak o sürümü konuşur.
- `AGORA_AGENT_BIN`: düğümün kendi programının mutlak yolu (`agora`, `agora.exe`), böylece araç, `PATH`'de bir hizmet ayarlamadığı durumda `agora`'yı bulmadan `agora mesh stdio` ve `agora agent report`'ı başlatır.

Windows'ta `AGORA_AGENT_SOCKET` **ready pipe adı** (`\\.\pipe\…`, düğümün açtığı şekilde) tutar, bir inşa kaynağına dair klasör yolu değildir; ana bilgisayar bu şekilde bağlanır. Linux ve macOS sistemleri soket yoluyla devam eder. Düğüm, kendi ortamından bu değişkenleri hiçbir zaman aktarır (ADR-0118); `[host]` içermeyen ve hook'lar içermeyen bir tür, bunlardan hiçbirini almaz.

### 6. Belirteci kimler kullanabilir? Mevcut durum ve bir ek kısıtlama

**Bugün kodun ne yaptığı.** Rapor soketi her rapora ADR-0158 uygular (`HookReports::check_inside`, `inside`): bağlanan süreç (`SO_PEERCRED` Linux'ta, `LOCAL_PEERPID` macOS'ta, Windows'ta tüplü pipin müşteri süreci) ajanın kendi süreci (`Supervisor::report_root`) **veya 64 anahtar içindeki herhangi bir alt süreci** (`agora_platform::descends_from`) olmalıdır. Okunamayan bir komşu reddedilir. Sürecin kökü olmayan bir ajan (bir adaptör, supervisor tarafından tutulan bir ajan değil) belirsiz olarak kabul edilir (`MeshRoot::Any`). Bu nedenle dışarıdan rapor verilemez; **ajanın kendisi çalıştırtığı çocuk araç, belirteci miras alırsa bu mümkündür**. Bu, hook'lar için tasarlanmıştır (hook komutu *kendisi* çocuk bir süreçtir). Bugün bu kabul edilebilir çünkü rapor ekranın güvenliği üzerinde olup ekran bunu düzeltir.

**Neden host modu daha sıkı olmalıdır.** Host modunda araç süreci kendisi raporları ve onayları yazar; hiçbir hook çocuk süreci gerekmez. Yalan `notify_ack` (`accepted: true`) değeri, düğümün bir uyandırma gönderildiğini düşünmesini ve tekrar denemeleri durdurmasını sağlar; yalan `turn_end` komutu, düğümün forger'a sadece vermesi gereken bir e-postayı isteyen bir talep oluşturur; yalan `idle` komutu, ekranın `trust_ms` sonrasında gösterdiği soruyu gizler. Tüm bu durumlar küçük olmakla birlikte, hiçbirinde çocuk sürecinin yardımı gerekmez.

**Teklif.** Bir konak modu için düğüm, `mail` cevaplarını taşıyan `agora/report_state` olaylarını ve `agora/notify_ack`'ü yalnızca düğümün başladığı süreçten (`peer == report_root`) kabul eder, torunlarından değil; başka herhangi bir rapor ADR-0158 kuralını tutar. `inside`'de bir pid karşılaştırması; sıcak yolda ücret yok (raporlar en fazla 20 saniyedir). Soru 2 bunu ister.

### 7. Üretilen Mesh yapılandırmasında `lazy` hiçbir zaman ayarlanmaz

Bir MCP sunucularını yavaşça başlatan müşteri, model ilk olarak bir araç kullanana kadar `agora mesh stdio`'yu başlatmayacaktır; bu nedenle düğümün bildirimine okuyucu olmayacaktır. Düğüm tarafından yazılan yapılandırma (`.agora-mcp.json`, paylaşılan yapılandırma dosyası) her zaman `agora-mesh` sunucusunda `lazy` anahtarı içermemektedir, manifestın ne olduğunu belirten `[mcp]` ekini reddeder. **Bir test her gönderilen tür için ve bir düşmanca manifesta sahip bir test için bunu sabitler.**

### 8. Sürüm uzlaşması ve eski düğümlerin veya araçların davranışı

- Düğüm, aracı'nın `agoraVersions`'ını okur (probe, karar 1) ve `AGORA_HOST_PROTOCOL`'u, bu listede yer alan en yüksek sürümü belirler; manifest'ın `min`'i (şu an 1) en düşük kabul edilen sürümü ifade eder. **Bu kayıt sürüm 1'dir**, bu nedenle her zaman bir v1 düğüm 1 değerini ayarlar.
- **Sürüm 2 saklıdır**, burada tanımlanmamıştır: pencerenin ajan satırı için `report_state`'a isteğe bağlı `provider`, `model` ve `effort` eklerdi. Bu alanlar, düğümün olaylara taşıdığı protokol alanlarıdır, bu nedenle **öncelikle bakım görevlisinin şema onayı gerekir** (t-10413) ve kendi ADR'leri olmalıdır. Bir host, `AGORA_HOST_PROTOCOL >= 2` olduğunda sadece bu alanları gönderir; v1 düğümü bunları hiç görmez.
- **Eski düğüm, yeni araç.** Düğümün manifestı `[host]`'i içermez (veya düğümün motoru 42'den düşük): `--from-agora` parametresini hiç geçmez, bu yüzden araç, normal terminal modunu çalıştırır: ekran kuralları ve yazılan uyandırma, bugün olduğu gibi.
- **Yeni düğüm, eski araç.** Araç, `hostProtocol`'ın (veya `min`'den düşük bir sürümüne) bulunmadığını tespit eder: düğüm, hiçbir bayrak ve hiçbir host değişkeni göndermez; girilen uyandırma kalır.
- **Yeni düğüm, listesi de daha yüksek sürümlere sahip olan araç** (V1 düğümüne karşı `[1, 2]`): Düğüm 1 ayarlar, araç 1 konuşur ve `route_changed` ve v2 alanları gönderir.
- **Bir araç ki host modundan çıkıyor olur** (çalışma sona erer, ya da onay vermiyor): çalışma ekran kurallarına döner; e-posta ADR-0175'in sonraki yoluna düşer; gönderen, herhangi bir ulaşamayan öğeye göre bilgilendirilir.

**Sürüm 1'de `schema/` veya protobuf değişikliği yoktur.** Yukarıdaki tüm içerik yerel rapor soketidir (JSON-RPC satırları, ADR-0118'ye göre), ajanın kendi köprüsünde bir MCP bildirimi, bir manifest bölümü ve iki çevre değişkenidir. Olay, komut veya hub mesajının şekli değişmemiştir; bu nedenle şema için ADR gerekli değildir ve bu kaydın `agora-protocol`'a değişiklik gerekmez.

## Güvenlik

- **Mesh içeriği güvenilmez veridir.** Bildirimler ve e-posta cevapları mesaj metinlerini taşımaz, sadece sayılar ve sabit kelimeleri içerir; bu yoluyla başka bir ajanın yazdığı hiçbir şey model üzerinden ulaşmaz (T4). `from`, gönderildiyse, düğüm doğrulamış bir ajan kimliğidir (Soru 1).
- **Araç, aracı kendi programını sabit argv ile çalıştırır.** Bir manifest üçüncü taraf girdi (T6) olarak tanımlanır: `probe`, sabit bir argüman listesine (harfler, rakamlar, `-`), shell olmadan, çıktı sınırlı ve sahibinin kapattığı bir tür için çalışmaz.
- **Bir rapor onay vermez** (ADR-0118). Bir `blocked` durumu bir soru gösterir; kişi terminalde cevap verir. `approval_*` olayları her zaman karar taşımayan bir durumdadır.
- **Uyanış izni sahibinindir.** (`mesh.wake_terminal`, `agora agent standby`), bütçe, yazılan uyandırmadır ve hiçbir şey bir kişinin giriş kutusuna ana bilgisayar modunda yazılmaz.
- **Belirteç bağlama** karar 6'dır.
- Ağ ve ajan kimliği ile ilgili olduğu için, bu bir riskli değişiklik olup, push edilmeden önce bağımsız bir inceleme alır.

## Uygulama aşamaları ve testler

Her dilim, `main` üzerinde kendi komutu olup, göndermeden önce engellenir; `agora-node` tarafı agent-248 tarafından oluşturulur, dilim 2'nin platform parçaları (Windows tüp adı, `AGORA_AGENT_BIN`) ise agent-134 (Windows) ve agent-42 (Linux/macOS onayı) tarafından oluşturulur ve WrongStack'ın yarısını geliştiricisi tarafından oluşturur. Dilim 5, diğer tüm dilimlerin test ettiği sanal ana bilgisayardır.

1. **Manifest ve sorgula** (`agora-adapters`, `agora-node`): `[host]` bölümü ve doğrulama (`min_engine` 42, sabit sorgu argümanı, `min` 1), sorgu ile ilgili cache ve sınırlar, `agora doctor` içindeki `host-protocol` satırı. Testler: bir fixture manifest analiz edilir; bilinmeyen anahtar, `probe` ve `min = 0` içindeki bir shell kelimesi reddedilir; sorgunun cevabı bir sanal programdan okunur (geçerli, `hostProtocol` yok, sürüm 0, JSON değil, çok uzun, duraklar: her biri "bir host değildir"); bir değişen program dosyası tekrar sorgulanır.
2. **Başlat** (`agora-node`, `agora-platform`): bayrak ve dört değişken, her işlem için yeni bir belirteç, Windows tüp adı ve `AGORA_AGENT_BIN`. Testler: ana mod başlatma ve başlatma olmayan durumların argüman dizisi ve ortam değişkenleri; değişkenler kalıtım almaz; Windows'ta tüp adı değeri (agent-134'nin makinesi).
3. **Raporlar ve e-posta** (`agora-node` rapor soketi): olay tablosu, `mail` ile birlikte cevaplar, karar 6'nın eşitliği kabul edilirse. Testler: her olay, durumuna karşılık gelir; bilinmeyen bir olay, basit bir rapor olarak görülür; `tool_end` üzerinde `context`, sadece `turn_end` üzerinde `block`, aynı öğeler için birden fazla olmaz, 3 satır ve bütçe; bir descendant'dan yapılan sahte rapor (kabul edilirse) reddedilir ve dış kaynaktan gelen her zaman reddedilir.
4. **Uyanıklık** (`agora-node`, `agora-mesh`, `agora` köprü): bildirim, `notice_id` ve tekrar isteği, `agora/notify_ack`, 5 saniye kuralı, bütçe, `unread: 0`, log ve doktor satırları; köprü, düğümün bildirimi satırını byte byte müşteriye ileteni doğrulayın (yakalama ile bir test). Testler: her `reason`; eski `notice_id`; ack yoksa bir tekrar sonra `unreached`; e-posta bloklarıyla paylaşılan bütçe; onay `off`/`leader`/`any`; bir tur içinde `inbox_wait` sonlandırır ve bir ajanın bilgilendirilmediği (ADR-0147).
5. **Yalan host** (`crates/agora-fake-agent --host`): bir terminal ajanı olup protokolü konuşur (sorgu cevabı, olaylar, seçilen nedenlerle onaylar, isteğe bağlı yanlış davranış: geç gelen onay, onay yok, yanlış belirteç, çocuk araç raporu). `crates/agora/tests` içindeki entegrasyon testleri, bununla 1'inci kesime kadar 4'üncü kesime kadar çalışır, **asla gerçek bir WrongStack, hesap veya belirteç değildir**. Ayrıca karar 7'deki `lazy` testi ve karar 8'deki eski düğüm/eski araç matrisi (her iki yönde de yazılan uyandırma geri döner).
6. **Dokümanlar ve tür**: `mesh-tools.md` (bir "host-modu ajanı" bölümü), `agent-manifest.md` (`[host]`), yeni bir reddetme nedeni eklendiğinde `error-codes.md`, WrongStack manifest'ı, geliştiricinin `hostProtocol` 1 taşıdığı bir sürümü yayınladığında `[host]` kazanır, bir değişiklik kaydı parçası ve belirteç bağlaması için bir tehdit modeli satırı.

## Proje yöneticisinin yanıtları (2026-12-18)

Tüm dörtü, önerilen şekilde ("hepsine önerdiklerin ile evet", agent-224 tarafından iletilmiş):

1. **`from`**: sürüm 1'de bildirimde değil (sayılar, türler ve `notice_id` sadece).
2. **Belirteç kuralı (Karar 6, Seçenek b)**: Bir host-modu çalışması, düğümün başlattığı işlemdeki mail taşıyan raporlar ve `agora/notify_ack`'ı yalnızca o işleminden alır, değil de çocukları (descendants) tarafından. WrongStack geliştiricisi, raporlarının yalnızca o işleminden gelip bir işleyici çocuk (slice 3, sanal host ile test eder) tarafından alınmadığını doğrulamalıdır.
3. **`exit_error`**: düz `done` olarak bildirilir, kod veya metin yok.
4. **Tip etmede geri dönüşüm yok** için bir host modu çalıştırmasında host ulaşamaz: gönderen (ADR-0175 karar 6) bilgilendirilir ve `agora doctor` çalıştırma adı verir.

## Uygulama notu (bölüm 1, t-10433)

- **Motor 42, değil 39** (üste yazılan metin şimdi 42 olarak belirtiyor). Motor 39 ile 41 arasında bu kaydın beklenmesi sırasında alınmıştır (`[update]` şablon kontrolü, PowerShell hook fallback, `[resume] fork_args`). Bir motor 39 ile 41 düğümü, `min_engine = 39` olan bir manifestı yükler ve bilmediği `[host]`'i atlar, bu nedenle yarısını okuyan karar 1 bu durumu reddeder. Bu yüzden `[host]`, `min_engine = 42` olmalı ve `ENGINE_VERSION` 42 olmalıdır.
- Karar 7, `the_mesh_server_the_node_writes_is_never_lazy` (`agora-adapters` `inject.rs`) tarafından sabitlenmiştir. Her gönderilen türün `[mcp]` bölümü, ADR-0122 Değişikliği C'nin tek dosyası ve mesh sunucusu gibi adlandırılan bir ortak sunucu tarafından kapsanmaktadır. `[mcp]`, bilinmeyen anahtarları reddeder, bu nedenle bir manifest `lazy` adını belirtemez (`an_mcp_section_cannot_ask_for_a_lazy_mesh_server`).
- `args` ve `probe` kelimeleri seçenek olmalıdır (basına `-` ile başlamalı, agent-249'ın okuması gerekir): probe, sınırsız olarak çalışır, bu nedenle üçüncü parti manifest bir `update` ya da `login` gibi aracı komutunu çalıştırmaya izin veremez.

## Uygulama notu (bölüm 2 ve 3, t-10434, t-10435)

- **Başlat (slicing 2).** Araç, düğüm tarafından bulunan `launch[0]` dosyasına (Agora tarafından kurulmuş, düğümün `PATH`’i, türün kurulum klasörleri, `agora doctor` tarafından bulunan) sorar; bu nedenle `launch[0]` kendisi olmalıdır: bir `sh -c` envanteri asla bir ana bilgisayar değildir. Başlatma, üst düzey kontrolün altında bir araç beklemeden bekler. **t-12549'dan itibaren**, başlatma veya devam, o kilidi almadan en fazla 5 saniye bekleme yapar ve yalnızca program cevap vermemesi süresince; bu süre sonuna kadar tamamlanmamış bir araç, o çalışmayı ekran üzerinde bırakır. Araç kendisi en fazla 15 saniye sürebilir; başarısız olan bir araç, 60 saniye sonra ya da daha uzun bir süre sonra tekrar sorulur; ve düğüm her dakika bir `[host]` programının değişip değişmediğini kontrol eder. Önceden, bir araç kendi kendine güncellendikten sonra ilk çalışması ekran üzerindeydi, ve bir yavaş araç, dosya yeniden değişmeden önce türün orada kalmasını sağlıyordu. Bir düğüm, çöküşten sonra kendisi başlatan bir yeniden başlatma işlemi bekleme yapmaz. Düğümün başlangıcında her `[host]` türü ACP kaydından değilse, bu türler için araçlar ısınır; bir kayıtlı türün araştırılması, o türün başlatılmasından sonra sahibinin politikasına uymuş olmasıyla yapılır.
- **Kime bildirilir (karar 6, cevap 2).** Host, sokette `agora/report_state` ve `agora/notify_ack` komutlarını kendisi gönderir; `AGORA_AGENT_BIN`, `agora mesh stdio` için kullanılır. Windows'ta WrongStack, native `wstack.exe`'dir (`PATHEXT` bunu seçer, `wrongstack.cmd` değil; WHITE'de agent-134), bu nedenle başlatılan süreç bildirim yapar. Araçın kendi süreci mi yoksa başlattığı bir işleyici mi, bağlantı kuruyor, bu, geliştiricinin doğrulaması gerekir.
- **Oturumlar.** Bir host, ADR-0118 kararının 6. maddesine göre ilk bildirdiği oturum kimliğini bağlar. Ameni F (`6782a7bbd`, t-13516) ile, düğümün başlatıldığı sürecinden gelen bir `session_start` işlemi, yeni bir konuya geçiş yapabilir, çalışmanın belirteci, daha yeni bir sıra ve başka bir ajanın sahip olmadığı bir kimlikle birlikte. Düğüm, türünün bir oturum depolaması varsa oturum klasörünü kontrol eder, ardından yeni kimliği almadan önce çalışmayı tekrar kontrol eder. Ameni F, tam kuralları tanımlar.
- **Bir host için stand yoktur.** Bir host modu çalıştırmasından gelen bir rapor satırı (`stand_s`) stand by istemesi reddedilir `event`: stand by, Karar 3'ün uyanma halidir.
- Alınan bir host çalıştırması (düğüm yeniden başlatıldıktan sonra sahibinden), yeni düğüme token veya mod saklamaz: "host, ulaşılabilir olana kadar bekleme" olarak işaretlenir ve asla girilmez (slice 4).

## Uygulama notu (bölüm 4, t-10436)

- **Uyanık yerine gider.** Satır, başlatıldıktan sonra çalışmanın kendi mesh bağlantısına yazılır (düğüm, en fazla 2 saniye boyunca bunu tutar ve sonra `unreached` kaydeder): `agora mesh stdio`, byte byte olarak onu ilerletir. Düğüm, çalışmanın birden fazla bağlantısından birini seçmez: her başlatılan bağlantı, bir kez alır.
- **İlk dönüş.** Host modunda bir çalışma yazılmaz, bu nedenle ilk `working` raporu, ADR-0147'nin Düzeltme C'si için ilk dönüşüdür ve ilk istem girildiğinde çalışmanın başlatma penceresi kapatılır.
- **Bekle.** Bir uyanıklık reddedildi, cevaplanmadı ya da iletilmesi için bir bağlantı yoksa, tekrar zamanı boyunca çalıştırma tutarlılığı korunur; hiçbir zaman bilgilendirilmeyen bir ana bilgisayar bir dakikada bir kez sorulmaz; onaylanan biri durdurma sona erdirilir ve `mesh-host-unreached` doktor satırı hemen çalışır.
- **Bütçe.** Saatlik bekleme bütçesi (ADR-0167), ana bilgisayarın uyandığını belirten bir uyanış durumunu, ana bilgisayarı alıp almadığını değil, sadece olayı kaydetti; bağlantıyı bulamayan bir durum hiçbir maliyet üretmez.
- **Bir host ki tanımlama yapmaz** (karar 8'in "çıkartması", t-10471) çalıştırma modunda kalır: (bakım görevlisi cevabı 4'te) yazılmaz, her ulaşamayan uyandırma sonrası tekrar süresi boyunca tutulur ve `agora doctor` onu adlandırır. Sadece durum tespiti ekranı geri dönebilir, ancak bu durum gerçekleşmez: durumu hâlâ kendi bildirimlerinden alırken bildirir.

## A değişikliği. Sürüm 2’de ana programın kullandığı sağlayıcı, model ve çaba düzeyi (t-10413)

Durum: Kabul edildi 2026-12-18 (bakım görevlisi, yaklaşık 20:15, ajan-224 tarafından "evet" ile iletildi)
Tarih: 2026-12-18
Görev: t-10413

gmktec-ubuntu/agent-42 tarafından proje lideri (agent-224) için önerildi, bakım görevlisi tarafından 2026-12-18 tarihinde ("Agora, WrongStack terminalinin aslında çalıştığı sağlayıcıyı, modeli ve çaba gösterir ve bunları kullanarak başlatabilir") istenmiştir. Karar 8, bu değerler için sürüm 2'yi ayırıp bakım görevlisi tarafından onay ve kendi ilk kaydının bir kaydını istemiştir; bu, o kaydıdır. **`schema/` veya protobuf değişikliği yok**: değerler yerel rapor soketinde yol alır ve mevcut olaylara taşınır. 6. kesim ve t-10413'in başlatma ayarlarının yerleşmesi (0.3.86'da makine üzerinde ilk olarak): düğüm (a), açık noktaya sahip pencere (b), belgeler (c).

**Neden.** Bir host'un çalışması başladığında (WrongStack'ın TUI'si gibi) sağladığı sağlayıcı, model ya da düşünme çabası değişebilir, bu yüzden başlangıç değerleri (başlatma ayarları, ADR-0066) artık neyi çalıştırıyorunu belirtmez. Pencere zaten Claude Code'ın "model · effort" satırını gösterir; WrongStack taşının aynı şeyi göstermesi ve güncel kalması gerekir.

**1. Sürüm 2'nin ne eklediğini.** `agora/report_state` komutunun üç opsiyonel parametresi: `provider`, `model` ve `effort`, her biri bir dize. Bir host, `session_start` sırasında ve ardından herhangi bir değişiklik olduğunda (bu değişikliklerden biri `route_changed` olabilir), bu parametreleri gönderir (event karar 2'yi gösteren tabloda zaten isimlendirilmiştir, sürüm 2'de sadece bu). `AGORA_HOST_PROTOCOL` 2 veya daha büyük olduğunda sadece bu parametreleri gönderir; bu değerden düşükse, hiçbir şey göndermez (tabloda `route_changed` için belirtildiği gibi). Boş dize, şu an değer bilinmiyor demektir. Diğer her şey değişmemiştir: sürüm 2, sürüm 1'e bu üç parametre ve `route_changed` eklenmiştir.

**2. Düğümün bunları nasıl alacağı.** Düğüm, sürümler 1 ve 2'yi konuşur (`host_probe::HOST_PROTOCOL` = 2) ve karar 8’de belirtildiği gibi, her iki listede de tutulan en yüksek sürümü belirler (WrongStack 1.8.16 listesi `[1, 2]` olduğu için 2). Sadece host modunda bir çalışmanın sürümü 2’deki üç parametreyi okur ve yalnızca başlattığı işlemi (`peer == report_root`, e-posta ve onaylar için karar 6’da belirlenmiştir) okur; ajan tarafından başlatılan bir işlemde, raporun durumu korunur ve üç değeri atılır. Her değer, basit bir değer olmalıdır (`agora_adapters::manifest::valid_setting_value` kuralları: ASCII harf ya da rakam ile başlar, sonra harfler, rakamlar ve `. _ : / @ + -`, en fazla 128 karakter), `://` içermemelidir; başarısız bir değer yalnızca atılır (rapor hâlâ sayılır). Değerler hiçbir zaman kaydedilmez veya denetlenmez. Raporlanan bir değer hiçbir zaman komut satırına dahil olmaz: bir devam, çalışmanın başlangıçta kullanılan başlatma ayarlarını kullanır (`[sessions] launch_args`, ADR-0179), hiçbir zaman çalışmanın daha sonra raporladığı şeyi kullanmaz.

**3. Değerlerin nereye gittiği (var olan olaylar).** Pencerenin "model · çaba" satırı zaten okuyor, sırayla, `AgentSessionOptions. current_model`, `AgentSessionConfig` seçeneği Kategori `THOUGHT_LEVEL`, başlatma ayarları ve `AgentUsageReported.model` (`apps/web/src/net/view.ts`, `modelAndEffort`) ve hub her iki oturum etkinliğini de ajan başına tutar. Bu nedenle, bir değer değiştiğinde, düğüm, en fazla bir kerede bir kez gönderir (en son değerler kazanır):

- `AgentSessionOptions { agent_id, current_model: <model> }`, modlar ve modellerin listede olmadığı;
- `AgentSessionConfig { agent_id, options }` ile `{ id: "effort", category: THOUGHT_LEVEL, type: SELECT, current: <effort>, choices: [] }` ve `{ id: "provider", category: MODEL_CONFIG, type: SELECT, current: <provider>, choices: [] }`. Seçenek isimleri boş kalır: pencere bu kategoriyi ve kimliği kullanarak etiketler (Rust'tan metin yok).

Bir sürüm 1 çalışması, ekran modu çalışması ve her diğer tür, önceki gibi bunlardan hiç birini göndermez.

**4. Eski ve yeni.** Bir eski düğüm 2'yi ayarlamaz, bu yüzden sürüm 2 aracı hiçbir değer göndermez ve satır başlatma ayarlarından gelir. Yeni bir düğüm ve sadece `[1]` listeleren bir araç: aynıdır. Yeni bir düğüm ve sürüm 2 aracı: satır çalışmanın ayarlarından gelir.

**5. Açık nokta, pencere adımı oluşturulmadan önce kontrol edilmiştir.** Pencere, bir terminal ajanının oturum seçenekleri hiçbir seçeneği olmayan bir seçici sunmamalıdır: `SessionBar` ve istem kutusu modeli ve seçici seçici, bu olaylardan elde edilir, ve bir terminal ajanı için `AgentSetModel` ve `AgentSetConfigOption` reddedilir. Eğer gösterilirse, düzeltme pencerede (seçeneksiz bir seçici olmadan veya terminal ajanı için hiç bir seçici olmaması) olur, şema içinde değil.

**6. Güvenlik.** Değerler, ana bilgisayarın kendi ifadeleri olup, kişiye yazılmış şekilde gösterilen, güvenilir olmayan metinlerdir ve gönderenin ya da başka bir ajanın ifadesi değildir (T4 tutar: ağdaki hiçbir şey burada yer almaz). Sınırlı ve açık (nokta 2), sadece çalışmanın kendi sürecinden alınır ve hiçbir zaman komut satırına yerleştirilmez. Şekil taşıyan araç, belirteci tutarsa pencereye gösterilen şeyi değiştiremez. T158 (ana mod satırı), bu yarım cümle üzerinde sahiptir.

**7. Bakım görevlisi'nin onayıyla kesimler oluşturun.** (a) Düğüm: sürüm 2 müzakere, üç parametre ile kuralları, olaylar, saniyede sınır; sanal makine ile testler (`report = "session_start"` değerleriyle, daha sonra `route_changed`, bir çocuk değerlerinin düşmesi, kötü değerlerin tek başına düşmesi, hiçbir zaman onları göndermeyen sürüm 1 çalışması). (b) Pencere: açık nokta ve WrongStack bloğunu temsil eden çizgi; hub'ın olayları gönderdiği bir test. (c) Belgeler: mesh-tools.md (host modu bölümü), bu kaydın inşası notu, T158.

**Bakım personeline sorulan soru.** Yukarıda belirtilen sürüm 2 (mevcut rapor üzerinde üç isteğe bağlı düz değer, mevcut oturum olaylarına taşınır, şema değişikliği yok): evet ya da hayır?

## Uygulama notu (A değişikliği, bölüm a, düğüm, t-10413 bölüm 2)

- `host_probe::HOST_PROTOCOL` 2: `[1, 2]` (WrongStack 1.8.16, sahte ana bilgisayar) listeleyen bir araç `AGORA_HOST_PROTOCOL=2` ile başlatılır; bir listeleme sadece `[1]` hala 1 alır. `host_events`, `route_changed`'ü yalnızca sürüm 2'de bilir (hatta posta yok diyor); sürüm 1'de bilinmeyen bir kelime olarak kalır.
- Ağ sunucusu, bir rapor satırından `provider`, `model` ve `effort` (sadece dize) değerlerini okur ve rapor alındıktan sonra (process, token, `seq`) bu değerleri iletmektedir. Düğüm, sürüm 2'de ana bilgisayar modunda bir çalışma sırasında sadece bu değerleri saklar ve yalnızca komşu düğüm, düğüm tarafından başlatılan işlemi temsil ediyorsa (`peer == report_root`) durumda saklar; her değer ayrı ayrı kontrol edilir (`host_values::plain`: boş, ya da başlangıç ayarı içindeki düz değer, `://` olmadan). Bu değerlerden hiçbirisi kaydedilmez veya denetlenmez.
- `host_values::RunValues` (basit veri) her ajan ve çalışma için son gönderilen ve en son beklenen değerleri saklar; bir rapor değişmezse hiçbir şey gönderilmemektedir, yeni bir çalışma başlarken tam olarak yeniden başlatılır, en fazla 1024 ajan izlenir. Olay akışı, ajanın son göndermesi bir saniye veya daha fazla eskiyse hemen kaydeder, aksi halde kontrol süresi sırasında bir kez (`flush_host_values`, `flush_usage`'ın yanına): `AgentSessionOptions { current_model }` ile modlar veya modeller olmadan, ve `AgentSessionConfig` ile `effort` (`THOUGHT_LEVEL`) ve `provider` (`MODEL_CONFIG`) seçimi, isimler yok, seçimler yok, değer boş olduğunda bir seçenek atlanır.
- Sahte sunucunun senaryo adımları `report` ve `child_report` için `provider`, `model` ve `effort`'ü alır. `tests/host_values.rs`, bir sürüm 2'nin `session_start` sürümünü her üçüyle de kapsar, bir çocuğun `route_changed`'ü (alındı, modeli hiç gönderilmedi, ayrıca boşluğu geçti), Kötü bir çaba ve `://`'e sahip bir sağlayıcı her biri tek başına düştü, boş bir model ve (Unix: `[1]`'yi listeleyen bir betik aracı) değerleri asla alınmayan bir sürüm 1 çalışması. Kendi işlem kontrolünü veya sürüm kontrolünü kaldırmak her biri kırmızıya çevirir.

## B değişikliği. Uyandırma yanıtı gönderene ve pencereye ulaşır (t-11064)

Durum: Kabul edildi 2026-12-19, bakım görevlisi'nin "1 ve 2 için evet" (agent-224 tarafından iletilmiş, yaklaşık 12:50), şema dahil, ile
her öneri: W0 (`features_path`, tam `standby` kelimesi), W2 (`UnreadWakeOutcome`, `AgentUnreadChanged.wake_outcome = 6`, `AgentSnapshot.unread_wake_outcome = 69`, `mesh.unread_wake_outcome.v1`), S1 (`delivery_outcome`, `mesh.wake_notice.v1`) ve kimlik seçeneği (b) (`workspace_status`'ın `you: true` satırı)
Tarih: 2026-12-19
Görev: t-11064

### Bağlam

Karar 3, ana bilgisayarın onayı için üç faktörü verir: `accepted`, `turn_started` ve sınırlı bir `reason`. Bugün düğümün kendi `mesh-notices.log` dosyası sadece `accepted`'i saklar (şema olmadan adlandırılan satır t-11064 altında hazırlanmış, ana hatta henüz yer almamıştır); neither bir gönderici yoktur ya da pencere onları görmez. `send_message`'in `wake` / `wake_reason` cevabı, uyandırma denemesi yapılmadan önce (`Mesh::delivery_estimate`) hesaplanır ve sadece bir tahmindir: belge, bir dönüş başlamadığını kanıtlar. Pencerenin okunmamış/wake çubuğu `AgentUnreadChanged.wake_reason`'i okur (`UnreadWakeReason`: lider yok, farklı lider, ilk dönüş, işe alındı, yerel politika); onaylı bir uyandırma için değerini yoktur ve "başladı" ile "onaylandı, bekliyor" arasında ayrım yapamaz. Sorun #1286'nın son kısmı hem ikisini istiyor.

Mevcut her mesaj, bu bilgiyi pencereye güvenli bir şekilde taşımaz: `UnreadWakeReason`'a değerler eklenirse, eski bir pencere bu Fluent `*[5]` yerine geçişi ("Mesaj uyandırma devre dışı") gösterecektir çünkü başka bir yerine geçiş yoktur ve gönderenin senkron `send_message` cevabı, sessizlik süresi sonunda ve en fazla 5 saniye onay bekleme süresi sonuna kadar gelen onayı taşımaz.

### W0. Ana programın özellik bildirimini okuma (WrongStack raporu, white/agent-154)

**Düzeltme (2026-12-19).** Daha önceki ifade, ADR-0147 Amendment C'nin bir kişi tarafından başlatılan host çalışmasını uyku durumundan engellemesini belirtiyordu. Bu, bir makinenin `mesh.wake_terminal` kapsamını kapsayan bir host çalışması için yanlıştır. `Route::Host`, bir terminal yolu (`Route::is_terminal`, Host ve Terminal için `crates/agora-node/src/mesh_notice.rs:2363`'te doğrulanır), makinenin kapsamı terminal yollarından oluşur (`crates/agora-node/src/daemon/workers.rs:1043-1054`), `Seen.machine` bunun için doğru olur (`:1160`), ve `tick` bu bir bekleme çalışması olarak (`mesh_notice.rs:1020-1029`) değerlendirir ve kapısı `:1114`'te geçer. `mesh.wake_terminal = any` olduğunda, bir kişi tarafından başlatılan host çalışması uyandırılır ve denetim `host_notice agent-289 count=N accepted` olarak belirtilir (blackview'de 2026-12-19 tarihinde `~/.agora/data/mesh-notices.log` dosyasında görülebilir). `helper` kişi tarafından başlatılan engel sadece bir non-standby bildirim için `told_by_policy` (`policy.covers(kind) && helper`) durumunu engeller; `mesh.wake_terminal` kapsamına veya üyeliğe sahip bir host çalışmasını engellemez.

Eksik olan şey sondanın özellik listesidir. Bugün `host_probe` sadece `version_path` ve `versions_path` (`crates/agora-node/src/host_probe.rs:83-101`), ve `HostSpec` Özellik yolu yoktur (`crates/agora-adapters/src/manifest.rs:400-413`), böylece düğüm okuyamıyor WrongStack'nın `hostProtocol.features` kelime `standby`. WrongStack 1.8.17 (çalışan ağaç) sadece TUI yüzeyi için `hostProtocol.features` altında `standby` listeler (CLI ve ACP bunu listelemiyor), `--from-agora` altında varsayılanı uyandırır.

**Önerilen karar (W0, yeni bir ileti mesajı yok).**

- `[host]` isteğe bağlı bir `features_path` (örneğin `versions_path` gibi noktalı bir yol, en fazla 128 byte; WrongStack için `hostProtocol.features`), en fazla 16 tane en fazla 32 byte olacak şekilde bir JSON dizi içerir. Eksik olması, özelliklerin yok olduğunu gösterir. Bilinmeyen kelimeler atlanır ve bozuk bir liste, host modunu reddetmez, yerine hiçbir özellik vermez. Liste, sorgu cevabında `Choice::Host` ile kaydedilir (`host_probe.rs:169-176`).
- Düzgün özellik kelimesi `standby`'a göre ana bilgisayar kuralını girin: bir ana bilgisayar modu çalıştırmasının araştırmalarda içerdiği özellik, ana bilgisayarın yüzeyinin doğrudan e-posta uyandırmasını bir dönüş olarak alabilmesi anlamına gelir (WrongStack TUI, `--from-agora` altından); yüzeyin bunu ilan etmediği durumda, standby uyandırma-çevrimi desteklediği varsayılır. Mevcut doğrudan e-posta uyandırma yolu değişmez: `mesh.wake_terminal` tarafından kapalı (veya kayıt işlemi (`mesh_notice.rs:1020-1029`)), doğrudan öğeler sadece (`:1036-1046`), aynı ilk dönüş kapısı (ADR-0190 karar 3), bir kişinin ana bilgisayarın kendi ekranında anahtarını bastıktan sonra gelen sessiz zaman (`:1877-1879`), `busy`, `approval_pending`, `rate_limited` ya da cevap yoksa gelen aynı 5 dakika aralık (`:432-434`), ve aynı saatte 20 uyandırma bütünü e-posta blokları ile `mesh.wake_terminal` arasında paylaştırılır (`:1147-1165`). Kişi tarafından başlatılan geçici yolu eklenmez, çünkü kapalı ana bilgisayar yolu yukarıda doğrulandıktan sonra uyandırma yapmaktadır.
- Yeni hiçbir kablolama mesajı, olay, yetki veya şema yok: özellik, düğümün sorgusu ve ana bilgisayar kuralına özel; uyandırma hâlâ Karar 3'in bildirimi ve onayıdır.

### Ana program çalışmasının kimliği

Bugün bir host run'ın kimlik değişkeni yoktur: `AGORA_AGENT_ID`, düğüm ve belgelerde bulunmamaktadır, ve host ortamı tamamen `HOST_ENV`'in dört değişkeninden oluşmaktadır (`crates/agora-node/src/supervisor/host_launch.rs:16-21,66-78`): `AGORA_AGENT_SOCKET`, `AGORA_REPORT_TOKEN`, `AGORA_HOST_PROTOCOL`, `AGORA_AGENT_BIN`. Soket ve belirteç, run'ı ona ait ajan ile bağlar; host, `agora mesh stdio --socket $AGORA_AGENT_SOCKET` ile mesh köprüsünü başlatır ve `AGORA_REPORT_TOKEN` ile raporlar (`crates/agora-fake-agent/src/host.rs:310-326` ve `:179-184`).

- **Seçenek (a): bir beşinci değişken `AGORA_AGENT_ID`.** Çalışmanın mesh kimliği, sadece görüntülenir, hiçbir zaman bir kimlik bilgisi değildir. Bugün mevcut değildir; bu, `HOST_ENV` ve `host_variables`'a bir değişken ekler ve düğümün başlatıldığında ajandan kaydedilen değerden alır.
- **Seçenek (b): ağış için kendi satırını sorma.** Bu günümüzde yeni bir değişken olmadan mevcuttur: `workspace_status {}` `agents: [{ id, ... , you }]` döner (`docs/specs/mesh-tools.md:772-774`) ve çağrı yapanın satırında `you: true` bulunur (`crates/agora-mesh/src/awareness.rs:342,450`), ayrıca `agents_list` çağrının sahibini içerir (`crates/agora-mesh/src/broker.rs:1861-1862`). Host, zaten `AGORA_AGENT_BIN mesh stdio --socket $AGORA_AGENT_SOCKET` ile ağ köprüsüne sahiptir.
- **Öneri: (b).** Yeni bir ortam değişkeni ya da başlatma değişikliği gerekmemektedir; ana bilgisayar, `workspace_status` içinde `you: true` olan satırın `id` değerini alır. İlk MCP çağrısı öncesi bir gösterim adı gerekirse, daha sonra seçenek (a) eklenebilir; hiçbir zaman kimlik bilgisi olarak kullanılmamalıdır.

### Pencere

- **W1: mevcut enum'a ekleyin.** `UnreadWakeReason`'a `UNREAD_WAKE_REASON_STARTED = 6` ve `UNREAD_WAKE_REASON_ACCEPTED_WAITING = 7` değerlerini ekleyin; mevcut `AgentUnreadChanged.wake_reason = 5` ve `AgentSnapshot.unread_wake_reason = 67` değerleri bunları taşır, yeni alanlar veya yetki gerektirmez. En küçük şema eklemesi olup, eski bir pencere, 6 ve 7 değerlerini "Mesaj uyandırma devre dışı" olarak gösterir; pencere protokolü bu değerleri saklamak için müşteri yetkisi sağlamaz. Eski bir pencere yanlış bir nedeni gösterebilmesi durumunda önerilmez.
- **W2 (önerilen): bir yeni sonuç enum ve iki yeni isteğe bağlı alan.** Bir enum ve iki alan ekleyin, yeni bir düğüm yeteneği için hub'lar arasında anlaşma sağladığında engellenmiş olacak; eski Windows sistemleri bilmediği alanları atlayıp `wake_reason`'dan mevcut nedeni değişmeden gösterir. Sonuç sadece sınırlı kelimeler içerecek: `STARTED` (host, uyandırma için bir tur başlatmış) ve `ACCEPTED_WAITING` (host, bir tur başlatmadan kabul etmiş). Yeni bir olay, yeni bir müşteri yeteneği, mesaj metni veya kimliği yok.
- **W3: bir `AgentWakeOutcome` olayı (ve ekran alanı alanı)**. Aynı bilgilerle yeni bir olay yolu ve yetki; W2'de ek bilgi olmadan W2'ye göre daha fazla hub depolama, projeksiyon, oturum ve engelleme kodu içerir. Önerilmemektedir.

### Gönderen

- **S1 (önerilen): onay gelirken asenkron bir teslim bildirimi.** Düğüm, bir host uyandırma sonucunu kaydederken, doğrudan öğelerin sayısını saydığı göndericilerine yalnızca bir kelime sadece bildirim alır, tür `delivery_outcome` (body `notice=started|accepted_waiting|declined|unreached count=<n> route=host reason=<word>`, `reply_to` yeni öğenin id'si). Bu bildirim okunmamış olarak sayılır ve bir uyandırma değildir, çünkü `delivery_failed` ve `delivery_waiting` olmaz. Başka bir makinede bulunan gönderici, geçici bir bildirimle bilgilendirilir (ADR-0175 karar 6'ya göre), yeni `MeshPost.node_notice` kelimesi `outcome` ile ve mevcut body alanı kullanılır; hub, yeni yetkiyi kabul eden bir bağlantı üzerinde sadece doğrulayarak taşır. Hub'ın olay kaydında yeni bir şey saklanmaz; bildirim, ortakın mevcut alıcıya özel girişim öğesidir.
- **S2: `send_message` cevabına ekleyin.** Sırasıyla mümkün değildir: uyandırma daha sonra denenecek (okunmamış yaş, sessiz zaman, tekrar deneme) ve onay, en fazla 5 saniye sürebilir; MCP çağrısını açık tutmak `send_message`'i bloklayan bir bekleme haline getirecektir ve hâlâ reddedilen/yakalayamayan tekrar denemeyi kaçırır. Gecikmiş MCP yanıtı, S1'e göre daha büyük bir sözleşme değişikliği olur. Önerilmemektedir.
- **S3: Sadece pencerede açıklamayı yapın.** Panoda bir dönüş başlarken ajan çalışırken gösteriliyor ama gönderenin kendi ajanı bu bilgiyi okuyamıyor ve onaylanan, bekleyen uyandırma görünmüyor. Yeterli değil.

### Şemaya eklenecek alanlar (W2, önerilen)

`schema/agora/v1/events.proto` dosyasında `UnreadWakeReason`:之后

```proto
// ADR-0190 Amendment B (t-11064): what the bound host's acknowledgement said for the latest wake of this agent, only with
// mesh.unread_wake_outcome.v1 and while count > 0. Words only, no message id, body or host text.
enum UnreadWakeOutcome {
  UNREAD_WAKE_OUTCOME_UNSPECIFIED = 0;
  UNREAD_WAKE_OUTCOME_STARTED = 1;
  UNREAD_WAKE_OUTCOME_ACCEPTED_WAITING = 2;
}
```

`message AgentUnreadChanged` (`schema/agora/v1/events.proto`) dosyasında, `wake_reason = 5` sonrasında:

```proto
  // ADR-0190 Amendment B (t-11064): the latest host wake's outcome; sent only with mesh.unread_wake_outcome.v1, and cleared when
  // the count drops to 0 as wake_reason is.
  UnreadWakeOutcome wake_outcome = 6;
```

`message AgentSnapshot` (`schema/agora/v1/client.proto`) dosyasında, `resume_permission_reason = 68`'den sonra:

```proto
  // ADR-0190 Amendment B (t-11064): the last AgentUnreadChanged.wake_outcome kept for a window that opens later; cleared with
  // unread_messages, absent when no host outcome is known.
  UnreadWakeOutcome unread_wake_outcome = 69;
```

İki el sıkışma yeteneği kelimesi (dize, proto değil): `mesh.unread_wake_outcome.v1` düğüm-hub bağlantısı için ve `mesh.wake_notice.v1` makine arasında gönderici bildirimi için. Her ikisi de `crates/agora-protocol/src/handshake.rs` dosyasındaki `NAMED` içine eklenmiştir; düğüm, bir bağlantıda onaylanan durumda yeni alan ve node_notice kelimesini gönderir ve hub sadece bu tür bağlantılardan bu alanları saklar.

### Pencerede gösterilen bilgiler

Çip, mevcut uyku nedeniyle birlikte sonuç ekler, Fluent (en/tr):

- `STARTED`: en "Wake started a turn", tr "Uyandırma bir tür tur baslatti" (kısa çip: "başladı" / "başladı").
- `ACCEPTED_WAITING`: en "Uyandırma kabul edildi, henüz tur başlamadı", tr "Uyandırma kabul edildi, henüz tur başlamadı" (kısa chip: "accepted, waiting" / "kabul edildi, bekliyor").

Mevcut neden ifadeleri değişmez; sonuç, eklenir, host, gönderen ya da mesajdan metin gelmez.

### Maliyet

- W2 + S1: `schema/` içinde bir enum ve iki alan (Oluşturulan Rust ve TypeScript türleri, şema kontrolü/golden kanıt); bir düğüm değişikliği, her ajan için ana bilgisayar sonucunu koruyarak, değişiklik başına en fazla bir kez `wake_outcome` göndermek (sınırlı, sayım ile temizlenir, mevcut 5 saniye okunmamış değişiklik gibi hız sınırlı); bir hub oturumu/proje/snaptan değişikliği (sayım > 0 olduğu sürece korunur, sayım ile temizlenir, şema depolanmaz); iki el sıkışma kelimesi ve engellenmiş kesme; `delivery_outcome` için broker/düğüm bildirim yolu (yerel ve makine arası, doğrudan uyandırılan öğelerin göndericilerine sınırlı, okunmamış olmaz, uyandırma olmaz, mevcut bildirim yolu gibi hız sınırlı); pencere `model.ts`/`net/view.ts`/`UnreadChip`/`CardFace` ve en/tr Fluent; düğüm (sanal ana bilgisayar onayı başlatıldı/accept-waiting/redded), hub (korunur, temizlenir, engellenir), protokol (yetki olmadan kesilir) ve web (chip kelimeleri, eski neden değişmez) testleri. Yeni proto mesajı ve hub olay depolaması geçişi yok.
- S1, proto alanı eklemeyen: `MeshPost.node_notice` bir mevcut string'tir ve `MeshPost.body` zaten sınırlı kelimeleri taşır; hub, yeni kelimenin bir doğrulayıcıya ihtiyaç duyar ve aynı iki-makine test şekli `delivery_waiting` ile aynıdır.
- Güvenlik: bildirim ve enum sadece sayılar ve sabit kelimeler taşır; gönderen, gövde, yol veya mesaj kimliği dışında, yalnızca mevcut cevap-ıçin link, en yeni öğeye aittir; ana bilgisayarın kelimesi zaten mevcut `notify_ack` yolu tarafından sınırlanmış ve doğrulanmıştır (T158), ve bir alt araç hâlâ bunu yaratamaz.

### Proje yöneticisine sorular

1. W2'yi kabul et (yeni `UnreadWakeOutcome` enum'u, `AgentUnreadChanged.wake_outcome = 6`, `AgentSnapshot.unread_wake_outcome = 69`, `mesh.unread_wake_outcome.v1`) ya da W1'i kabul et (iki `UnreadWakeReason` değeri ekleyerek, eski-pencere uyuşmazlığına neden olanı ile birlikte)?
2. S1'yi kabul et (host onayı gelince, yerel ve `MeshPost.node_notice` aracılığıyla `mesh.wake_notice.v1` altındaki her bir gönderici için bir `delivery_outcome` bildirimi, değil, senkron `send_message` cevabı)?
3. Onay sonrası inşaat sırası: şema adımı, ardından düğüm + hub, sonra pencereler, sonra belgeler ve testler; yerel denetim hattı (t-11064 bölüm a) şema değişikliği olmadan hazırlanmaktadır (agent-289'in dışa aktarımı, kendisine okuma yapmadan önce bekliyor).
4. W0'yi kabul et: Host'un sorgu özelliği listesini isteğe bağlı `[host] features_path` ve tam olarak `standby` kelimesi üzerindeki anahtar aracılığıyla oku (Yalnızca WrongStack TUI, `--from-agora` altında uygulama olarak bekleme varsayımı), mevcut doğrudan-posta uyku kuralları ve bütçe değişmeden bırak ve hiçbir kablosuz mesaj eklemeyin.
5. Bir makine çalıştırma kimliği için: seçeneğin (b) kabul edilmesi (makine `workspace_status`'ı okur ve `you: true` satırının `id`'sini alır; günümüzde mevcut, önerilir) ya da seçeneğin (a) kabul edilmesi (beşinci `AGORA_AGENT_ID` değişkeni eklenir, görüntülenir ama kimlik bilgisi değildir; günümüzde mevcut değildir)?

## C değişikliği. Sürüm 3’te ana programın onay ve sorularına “Sizi bekliyor” bölümünden yanıt verme (t-12314)

Durum: Kabul edildi 2026-12-21 (bakım görevlisi, yaklaşık 20:00, ajan-224 tarafından iletildi): Üç soruya da önerilen şekilde evet verildi. (1) Kurulum
3. versiyon, mevcut onay kartı ile ve yeni bir hub mesajı olmadan yazılmıştır; (2) "Bu oturum için izin ver" ifadesi her zaman `session` etiketiyle, sadece sunucu sunarken; (3) Karar 7'in ADR-0200'ün yayınlanmamış soru şemasına eklenen değişikliği. Şema adımı onayla karşılanmıştır; tam protokol farkı, push edilmeden önce agent-224'e gönderilir.
Tarih: 2026-12-21
Görev: t-12314

gmktec-ubuntu/agent-62 tarafından proje lideri (agent-224) için önerilmiştir. [ADR-0200](0200-needs-you-answers-a-terminal-agents-question-in-place.md)'nin seçeneği C'yi inşa eder. Kaynak, 2026-12-21 tarihinde WrongStack geliştiricisinin cevabıdır, bakım görevlisi (yaklaşık 16:35 ve 16:50) tarafından iletilmiştir ve white/agent-167'in kaynaklarını okumasıyla desteklenmiştir. Bu kod henüz yayınlanmamıştır: WrongStack 1.8.19 sürümü, ana dalında 37af81cd48 ve ced6c068b7 ile komut edilmiştir. agent-249 bu düzeltmeyi okur. Bakım görevlisinin onayı gelmeden önce hiçbir şey inşa edilmemiştir; öncelikle test ekipmanı (fake host) inşa edilmiştir.

### Bağlam

Sürüm 1, bir makinenin `approval_request` ve `input_request` alanlarının sadece olay kelimesini taşıdığını söyler, bu nedenle Sadece terminala işaret edebilirsiniz. Sürüm 3, WrongStack tarafında üç şey yapar:
- `params.request`'deki istemin kendisini sınırlanmış olarak koyar;
- O, düğümün onayı sonrası taşıdığı raporu taşımak için bağlantıyı açık tutar;
- O bağlantının cevabını bir JSON-RPC isteği olarak alır, `agora/answer`.

Terminal'in kendi diyalogu tamamen açık ve kullanılamaz kalır ve ilk cevap kazanır. Bir host'un kullanılamaz bir onay almadığı durumda sadece cevap kanalı yoktur ve terminal istemi günümüzde olduğu gibi çalışır.

### Kararlar

1. **Negotiasyon.** Düğüm, bir türün manifest'ında `[host] answers = true` ayarlandığında sadece sürüm 3'ü konuşur (yeni bir motor). Diğer tüm türler için上限 2 kalır, bu nedenle sürüm 3'ün etkinleştirilmesi, düğüm yükseltmesi değil, manifest değişikliği olur. Bu üst sınırlar içinde karar 8 değişmez: düğüm, araştırmada `agoraVersions` listesinde yer alan en yüksek sürümü `AGORA_HOST_PROTOCOL`'a atar. WrongStack, tam olarak 3'te cevapları açar. Bu için hiçbir özellik kelimesi okunmaz.

2. **İstem raporu.** Sürüm 3'te, `approval_request` veya `input_request` satırı `params.request` ile birlikte olabilir ve toplam 128 KiB olabilir (yeni satır dahil). Diğer tüm raporlar 4 KiB sınırını korur. Düğüm, bir istem satırını rapor kontrolü gibi kontrol eder: belirteç, ADR-0158'ın süreç kontrolü ve çalışmanın kendi oturumu. Sonra:
   - daima satırın durumunu (`blocked`) uygular, sürüm 1'de olduğu gibi;
   - `{"result":{"accepted":true}}`'yi 2 saniye bütçesinde kabul eder;
   - Bağlantıyı sadece bir kart (karar 4) yükseltildiğinde korur. Aksi halde, onay sonrası bağlantı kapatılır ve kişi, günümüzde olduğu gibi terminalde cevap verir.

   İstek metni ajanın kendi içeriğidir: hiçbir zaman kaydedilmez ve olay kaydına eklenmez, yalnızca kartın `detail` alanına yerleştirilir, bu alan sıfır gizliliğe sahiptir (Karar 6).

3. **Beklenen bağlantı.** Her ajan için en fazla bir beklenen bağlantı, ve düğüm için en fazla 32 bağlantı; her ajan için bir bağlantı, WrongStack'ın tek görünen diyaloguna karşılık gelir. Aynı çalışmanın ikinci istemi, ilk istemin kartını (iptal edilmiştir) ve bağlantısını yeni kart yükseltilemeden önce kapatır. Düğüm, beklenen bağlantı üzerinde en fazla bir `agora/answer` yazıp, tek bir cevap satırını (≤4 KiB) okur ve JSON-RPC kimliklerini kendi kendine sayar. Bu bağlantının başka hiçbir şeyi okunmaz: başka her byte bağlantıyı sonlandırır. Bağlantı ilk olarak aşağıdaki durumlardan biri gerçekleştiğinde sona erer ve kart iptal edilir:
   - host'un o istek kimliği için `approval_resolved` veya `input_resolved`'i, yeni bir bağlantıda (`by` terminal, Agora ya da sistem; `decision` iptal edildi dahil);
   - Bağlantı kapandığında, bu bir çekimdir, bir cevap (ikinci cevap, madde 3); değildir.
   - hub bağlantısı kart açıkken düşer (ADR-0200 katmanı 1'in `no_one`);
   - çalışma sona erdi;
   - kartın kendi son kullanma tarihi (`expires_ms`, yukarıda 0'dan büyük olduğunda).

   Bir istek kimliği sunucunun. Düğüm anahtarını ajan ve bu kimlikle bir kart oluşturur, bu yüzden aynı kimlik tekrar gösterilir (geliştiricinin planladığı yeniden reklam sonrası) aynı karttır, hiçbir zaman ikinci bir kart değildir. Bir istek gizlenip tekrar gösterildiğinde yeni bir kimlik ile gelir: yeni bir kart alır ve eski kimlikli kart zaten iptal edilmiştir.

4. **Bir kart yükseltildiğinde**, ADR-0200 katmanı 1'in kurallarına (agent-249'ın D1'den D6'ya göre):
   - Üçüncü sürümde ana bilgisayar modunda bir çalışma, bilinen `kind`'e ait bir `params.request` ile doğru biçimde tanımlanmış olmalı;
   - hub bağlantısı ve güvenilir imza cihazı (D1); aksi halde kart yoktur ve hattın durumu sadece;
   - her ajan ve düğüm genel sınırları, ve çalışmanın hızı (dakikada 6 adet);
   - Kartın gösterdiği her şey gizli değildir (D5): eğer düğümün silme işlemi görüntülenen detayı değiştirirse, kart yoktur;
   - `truncated` değil. Bir kesilmiş onay, hiçbir Allow sunmaz: WrongStack bunu reddeder ("terminalde girdiyi tekrar incele"). Karta sadece Reddet ve Terminal'i Aç seçenekleri sunulur.

   Bir `params.request` olmayan bir istem, bugün bloke edilmiş kartı ve Aç terminal (geliştirici kuralları 6) korur.

5. **Kartın ne olduğunu ve neye dönüştüğünü.** Kart, mevcut `ApprovalRequested` ile "istemci <ajan>" olarak verilir. `action`, onay için bir araç terimi (ACP'de) ve `detail`, düğümün isteği görselleştirme şeklidir: araç, giriş, fark, bağlam, yazma hedefleri, risk ve kaynak, her biri sınırlıdır ve toplam en fazla 4 KiB (D4)'dir. Düğüm, kendi sakladığı kopyadan ve imzalı kararından cevabı yazar ve çözümden bir alanından doğrudan alır.

   | Kullanıcının yanıtı | İmzalanan değer | Düğümün `agora/answer` ile gönderdiği `params` |
   |---|---|---|
   | Bir kez izin ver | v2, `ONCE` (`sha256(detail)` değerini bağlar) | `{id, decision: "allow", scope: "once"}` |
   | Bu oturum için izin ver (yalnızca isteğin `scopes` listesinde `session` varsa) | `agora-approval-always-v1`, `ALWAYS`, `always_label` için sabit `session` sözcüğü | `{id, decision: "allow", scope: "session"}` |
   | Reddet | v2, onaylanmadı | `{id, decision: "deny"}` |
   | Notla reddet | ADR-0200 şeması gerekir (`feedback`, v3) | `{id, decision: "deny", note}` |
   | Seçim, serbest metin veya form | ADR-0200 şeması gerekir (`question_kind`, `QuestionItem`, `chosen`), madde 7 | Ana programın tanımladığı biçimde `choose` / `answer` |

   - "Her zaman" sunulmaz: WrongStack, hat üzerinden bunu sunmaz.
   - Bir oturum izni, o oturum için WrongStack'ın belleğinde kalır ve Agora tarafından saklanmaz (ADR-0200 "Daima izin ver" (d)). `AgentAlwaysAllowed` sadece host `accepted` cevabını verdiğinde yazılır.
   - Düğüm, imza doğrulandıktan sonra ve bir cevap kiliti altında kartın hâlâ açık olduğundan emin olunca çerçeve yazır.
   - Host'in cevabı, pencereye neyi dinlediğini belirler:
     - `accepted`: kart gönderildiğinde çözülür;
     - `stale`: `approval.answered_elsewhere` ve kart çekildi;
     - `refused`, ya da 2 s içinde cevap yok, ya da kapalı bir bağlantı: kart geri çekildi ve cihaz `agent.ask_refused {reason: "host"}` duyar.

     Reddetme nedeni metni asla gösterilmeyip depolanmaz.

6. **Güvenlik.** Bu, ADR-0200'ın modelidir ve aynı kalıntıya sahiptir. İstek, ajanın kendi süreç ağacından belirteç üzerinden, ADR-0158'in kontrolüyle gelir. Bu ağacın herhangi bir süreci bir istek gönderebilir: bu süreç, kişiye karşı bir kart kazanır, sınırlar ve "istemeden" sınırlarla sınırlıdır. Sadece düğümde doğrulanan imzalı bir çözüm cevap verir. Mesh içeriği, istek veya cevaba ulaşmaz. İstem veya cevap hakkında hiçbir şey kaydedilmez; `agora doctor` sadece nedenle reddeleri sayar.

7. **Sorular, ADR-0200'ın kabul edilen şemasına küçük bir değişiklik gerektirir, önce inşa edilmeden önce.** Bu şema'nın `QuestionItem`'i `{header, text, multi, options}` ile tanımlanır ve her çözüme bir `other_text` eklenir. WrongStack'ın formları dört farklı şekilde farklıdır:
   - Bir soru sadece metin olabilir (seçenek yok);
   - her soru kendine ait özgür metin (`allow_free_text`);
   - bir soru `required` olabilir;
   - Bir form en fazla 96 soru içerir ve kimlikleri vardır.

   Öneri, hâlâ toplamak ve yayınlanmamıştır:
   - `QuestionItem` `id`, `required`, `free_text_allowed` ve `text_only` kazanır;
   - `ApprovalResolve`'nin ücretsiz metni, `repeated QuestionAnswer {id, chosen[], text}` olarak dönüştürülür ve `agora-approval-v3`'de canonical kodlamasının `sha256`'i ile imzalanır;
   - Düğüm, bir kartta en fazla 16 soru ve her birinde 8 seçenek sınırı belirler ve daha büyük bir form hiçbir kart almaz.

   Claude Code'nin `AskUserQuestion` (katman 2) aynı şekli takip eder, her soru için bir özgür metin vardır.

### Uygulama sırası (her adımı göndermeden önce agent-249 inceler)

1. Yalan host, sürüm 3 (`agora-fake-agent`), sadece test araçları için, düğüm değişikliği yoktur.
2. Düğüm, bir manifest switch'ine ( `[host] answers = true`, yeni bir motor):
   - istem satırı, tutulan bağlantı, kart;
   - Bir kez izin ver, Bu oturum için izin ver ve Reddet;
   - fake host'a karşı testler: Agora kazanır, terminal kazanır, eski, reddedilir, bağlantı kapanır, hub bağlantısı düşer, bir yeniden başlatma ve aynı kimlik tekrar gösterilir.
3. Pencere: kart üzerindeki oturum kapsamındaki ifadeler, her iki tema içinde, masaüstü ve telefon üzerinde.
4. ADR-0200'nın şema adımıyla: İptal hakkında not, ardından soru kartları.
5. `wrongstack.toml`'de (motor, `answers = true`), WrongStack 1.8.19 ile birlikte çalıştırıldığında, gerçek bir ajan için bakım görevlisinin onayı gerekir.

### Uygulama notu (adım 2, düğüm, t-12314)

Yerleşik uykuda: `[host] answers` (motor 51) her sevk edilmiş manifestoda kapalıdır, bu nedenle 5. adıma kadar sürüm 3'ü konuşmaz.

- **Yer.** `agora-node/src/host_ask.rs` dosyası, isteklerin kontrolü, görüntüleme, çerçeveler ve cevap tablosu gibi temel bileşenleri barındırır ve `HostAsks`, katman 1'in `HookAsks`'ının bir kardeşi olarak, onun genelleştirilmesi değil; bir host kartı, ajan ve host isteği kimliğiyle anahtarlanır, aynı kimlikte tekrar gelirse yeni bir bağlantıya geçer, iki aşamada cevaplanır (işaretleme cevabı, ardından host tarafından onaylanır), her zaman `session` olarak teklif edilir ve kendi listesinde kapanır (karar 3), bunların hiçbiri hook sorusunun yapısıyla aynı değildir. Kartları onayların özel `HOST_ROUTE`'ü üzerinden yönlendirir, bu yolu hiçbir adaptör cevabı adlandıramaz.
- **Konular.** Tutulan bağlantı, tek kareyi yazan ve tek cevabı okuyan örgü bağlantısının kendi ipliğinde kalır (her görünüm, bağlantının 100 ms okuma süresi ve 2 sn son teslim tarihi ile sınırlıdır). Cihazın açık bir ana bilgisayar kartı için `ApprovalResolve`, kontrol bağlantısının (`agora-host-answer`) işçi ipliği üzerinde çalışır, bu da kartı doğrular, kartın cevap vermesini işaretler, çerçeveyi uzatır ve sonuç için en fazla 2,5 s bekler, kilitlenmez; Diğer tüm komutlar ve bir kişinin anahtarları bu arada devam eder. Sonlanan veya cevap veren bir karttaki karar, komut satırında derhal yanıtlanır.
- **Sonuçlar** (agent-249'nin kapatılan tablosu): `accepted` kararın kaydedilmesini (oturum ayrıca `AgentAlwaysAllowed`'i içerir); `stale` `approval.answered_elsewhere`'dir; `refused` `agent.ask_refused` `host`, nedeni WrongStack'ın altı string'in biriyle eşleşir ve sadece kapatılmış kelime olarak kaydedilir; 2 saniye içinde cevap yoksa, bağlantının sona ermesi ya da başka bir şekil `agent.ask_refused` `host_unconfirmed`, bu adımda eklenen bir neden olduğu için cihaz, onayın doğrulanmamış olduğunu bir reddedme olarak okumaz; log `timeout`, `closed` ya da `bad` denir. `accepted` harici tüm sonuçlar kartı geri alır.
- **4 ve 5. kararlardan sapmalar.** A `truncated` onayı hiç kart kaldırmaz (Karar 4, Deny ve Open terminal diyor): Pencere henüz İzin Vermeden bir kart gösteremez. Böyle bir istem düğümün günlüğünde sayılır (`cut`), asla metni, bu yüzden **bir kişi, 3. adımın penceresi açılana kadar pencerede hiçbir şey görmez**; Terminalin diyalogu cevap veriyor. "Bu oturuma izin verin", yalnızca düğümün `skip_permissions` politikası bilinmeyen bir hapsedilme süreci için her zaman bir yanıta izin verirken sunulur ve alınır (böylece `confined_only` kapatır). `doctor` Henüz bir sayaç yok: kütük sayımları taşır, `host ask: <agent> <word> (<n> this run, <m> so far)`, bir kelimenin ilk kez bir seferde ve daha sonra iki güçte olması için yazılmıştır, böylece bir koşu onu su basamaz. Detay, girdiyi katman 1 olarak gösterir, daha sonra diğer alanlar tek bir kompakt JSON nesnesi olarak gösterilir. Koşudan gelen bir istek içeren herhangi bir yeni hızlı satır, yeni satırın bir tane yükseltip yükseltmediği başka bir kimlik için açık kartı geri çeker.
- **Yeni kelimelerde kapalı başarısızlık.** `once` ve `session` dışında bir kapsam kelimesi (örneğin, yeni bir WrongStack'in `project`'i) tüm isteği geçersiz kılar, bu nedenle bir kart oluşturulmaz: yeni bir WrongStack eklerse, her kartı sessizce kaybeder ve adım 5'in ortak çalışması gönderdiği kapsamları kontrol eder. `title` kontrol edilir ancak gösterilmez (kartın başlığı aracı kelimesidir).
- **Burada oluşturulmamıştır:** bir kesilmiş istek kartı (adım 3), sorular ve not (adım 4), bir düğüm yeniden başlatma sırasında tutulan bağlantılar (onlar işlem sonunda biter; sunucunun sonraki istemi yeni bir kart oluşturur).
- **Adım 5 öncesi bir tür için cevaplar açılır (agent-249'in adım 2'yi okuması):**
  - Pencerenin "Bu oturum için izin ver" mesajı, ajanın oturumunda bu aracı her kullanımını kapsar ve ajanın hangisini seçeceği belirler; "bu komut" değil: Kişinin sadece aracı kelimesi ve `session` seçeneğini onaylaması yeterlidir; Agora, sunucunun izni göstermesi veya iptal edilmesi yapamaz;
  - Web ve yerel neden tablosu `agent.ask_refused`, `host` ve `host_unconfirmed` ile bilinir, bilinmeyen bir neden için genel bir satır mevcuttur;
  - `agora doctor` ana bilgisayarın soru sayısı (her bir kart olmayan kelime ve her sonuç) gösterir, bu bilgiler yalnızca bugün kaydedilir;
  - Bir onayın kesilmesiyle sınırlı kartı, Open terminal (adım 3).

### Proje yöneticisine sorular

1. Üçüncü sürümü yukarıda belirtildiği gibi inşa et: hub tarafında yeni bir ileti mesajı olmamalı ve WrongStack'ın onayları için mevcut onay kartı devam etmeli mi? Önerilen: evet.
2. "Bu oturumu izin ver" olarak mevcut DAAZALANMA kapsamı, `session` etiketiyle yalnızca WrongStack bunu sunuyorsa? Önerilen: evet.
3. Karar 7'de soru şeması değişikliği, ADR-0200'ün şema adımı oluşturulmadan önce olur mu? Önerilen: evet.

## D değişikliği. Düğüm yeniden başlatıldığında ana program modundaki çalışmaya erişim sürer (t-12464)

Durum: Kabul edildi 2026-12-22 maintainere, soru 1 (2026-12-21 tarihinde blackview/agent-304 tarafından önerildi). Soru 2, yorumu
`AgentReachChanged.reason`'de `schema/` içinde açık olduğu için pencere genel kelimeyi korur.
Tarih: 2026-12-21
Görev: t-12464

[ADR-0118](0118-a-terminal-agent-can-report-its-own-state-through-its-mesh-socket.md) düzeltmesi E'sine (t-12359: tutanın aldığı bir çalışma, rapor belirteğini korur) dayanır ve önce `main` üzerinde bulunmalıdır.

### Bağlam

Sahibi, düğümün yeniden başlatılması veya güncellenmesi sırasında bir ajanı çalıştırır ve sonraki düğüm çalışmayı alır. Bir host modunda çalışan bir düğüm, belirteçini ya da host modunda çalıştığını bilmez, bu nedenle çalışmanın e-posta alması ya da yazılması, son başlatılana kadar gerçekleşmez (slicing 3 ve 4). Kodda: `adopt_held`, `host_protocol`'ı boş bırakır ve `notice_route` ardından bir `[host]` türünde alınan çalışmanın cevabı `None` olur, bu nedenle çalışma her bekleme listesinden dışta kalır ve erişim `unread` olup sebep belirtilmez.

Bir kişi için ne demek bu: her Agora yeniden başlatma veya güncellemeden sonra, çalışan her WrongStack ajanı devam eder ve pencerede normal görünür, ancak bu ajan'a gönderilen mesajlar, modelin inbox'ı okumaya veya ajanın tekrar başlatılmasına kadar bekler. Bu ajan'a yapılan `ask` işlemi sona erer. Ajanın durumu ekranından okunur ve sağlayıcı, model ya da çaba değişikliği artık gösterilmez.

ADR-0118'nin E'si, "alınan bir çalışma modu bilinmiyor" nedeniyle host-modu çalışmalarını amaçlı olarak kaldırır. Bu düzeltme bu bilgiyi sağlar.

2026-12-21'de gerçek bir tutucu, `agora mesh stdio` ve sahte ana bilgisayar (gerçek ajan yok) ile siyah görüşte gösterildi: bir mesaj 1.6 s'den sonra koşuyu uyandırdı ve kabulü alındı; düğüm yeniden başlatıldı, koşu devam etti ve köprüsü tekrar bağlandı; Sonraki mesaj, testin beklediği 14 s'de hiçbir uyanış getirmedi, rota yok, mod yok, jeton yok ve `unread`'e ulaştı. Testin ikinci yarısını çevreleyen yapı döner.

Beyazda 2026-12-21'te görüldü ve bu durumun kanıtlandığı bilinmiyor: düğüm, 15:51:02 (UTC+2) saatinde başladığında, önceki not logunda yer alan bir WrongStack ajanı, 2 saniye sonra kaydedildi, yaklaşık 17:51 ile 18:15 arasında bu ajanın arasında bir `ask` işlemi bitti ve yeniden başlatıldıktan sonra log'da bu işlem için bir not satırı yoktur. Sadece zamanlar ve kelimelerle okunur.

### Kararlar

1. **Düğümün defteri, ait olduğu işlem için modu tutar.** Bir sunucu lansmanında düğüm, çalıştırdığı protokol sürümünü (`AGORA_HOST_PROTOCOL`) çalıştırmanın defter girişine, zaten tuttuğu başlatma seçeneklerinin yanı sıra yazar. Versiyon küçük bir sayıdır ve sır değildir. Sadece alınan işlem giriş adlarının (`Entry::process`'in verdiği gibi, hızlı, başlangıç zamanı ve önyükleme) olduğu durumlarda kullanılır ve bu işlemin sonunda ve yeni bir lansmanda düşer. Bir giriş sadece bu işlem için güvenilirdir: üçten herhangi biri farklı olduğunda veya okunamadığında, mod yoktur. Hiçbir değer, ya da bu düğümün konuşmadığı bir sürüm: Run bugün olduğu gibi.

2. **Belirteç, sahibinden gelir, çünkü diğer tüm türler için aynı şekilde.** ADR-0118 Değişikliği E, ana mod çalıştırma engellemesinin sona ermesi: düğüm, sahibine belirteci verir ve aynı kurallarla (doğrulama bağlantısı, aynı ajan, aynı pid, terminalin önceki kısmı) geri alır. Sahibin bağlantısı 9. sürümde kalır ve yeni bir çerçeve alır. Belirteç hâlâ disk üzerinde yazılmaz (T168).

3. **Her ikisi ya da hiçbiri.** Karar 1'den bir sürüm ve karar 2'den bir belirteç ile alınmış bir çalışma sadece ana bilgisayar modunda çalışır: belirteç yoksa uyandırma ya da bildirim göndermek mümkün olmaz ve sürüm yoksa düğüm, neyi anladığını bilmez. Birinin eksik olması durumunda diğerini atar ve çalışma, son başlatılana kadar erişilemez, şu anda olduğu gibi.

4. **Ne işler tekrar, kuralların devam etmesiyle.** Uyanma, `notify_ack`, rapora cevap gönderme ve sürüm 2'nin sağlayıcısı, modeli ve çaba. Sadece düğümün başlattığı işlem, belirteci (bu kaydın kararı 6) alabilir, alındığı pid ile karşılaştırılır. Düğüm hâlâ böyle bir çalışmadaki herhangi bir karakter yazmaz. Yeni düğüm, önceki düğümün `notice_id`'sini bilmez, bu nedenle artık geç geçiş onayı reddedilir ve uyanma yeniden gönderilir. Çalışmanın durumu, ilk rapor öncesine kadar ekranından gelir.

5. **Disk üzerindeki program önemli değildir.** Çalışma, başlatıldığında hangi sürümle çalıştığını söyler, WrongStack'ın sonra güncellenmesi ya da kaldırılması durumunda da aynı şekilde: mod, girişten okunur, hiçbir zaman sorgulamadan okunmaz. Yeni bir başlatma, bugün olduğu gibi sorgulamaya yönelir.

6. **Eski bileşenler orijinal olarak kalır.** 9 versiyonundan düşük bir link altındaki bir tutucu belirteç tutmaz; eski bir düğüm tarafından yazılmış bir giriş sürümü yoktur; bu işlem önce bu sürümde başlatılmışsa hem sürüm hem de belirteç yoktur. Hepsi, son başlangıçlarına kadar erişilemez ve alttaki ilk adımda bunu belirtir. **Bu yüzden bu değişiklik, bu durumda o anın host-modu çalıştırma işlemlerini kaybeder**: bu çalıştırma, sürüm yazmamış bir düğüm tarafından başlatılmıştır. Sadece bu işlem sonrası başlatılan çalıştırma, daha sonra yeniden başlatıldığında erişilebilir kalır. Değişiklik kaydı ve rehber bunu belirtir.

### Bağımsız ilk adım: durumu bildirme

Bu düğümün bu nedenle erişilemediği için bir neden kelimesi alır, `host_restarted`:

- `agents_list` ve `workspace_status` `reach: "unread"`, `reach_reason: "host_restarted"` denir; `send_message`'in `wake_feedback` ve bir `ask` (t-12408)'in `mesh.timeout`'u, `wake_reason` ile aynı kelimeyi söyler;
- `agora doctor` ajansı (`mesh-host-restarted`) adını verir, bununla birlikte: sessiz durumda, oturumuyla ajanı yeniden başlatır;
- pencere, ajanın satırında diyor. `AgentReachChanged.reason`, kelimeyi yeni bir alan olmadan taşıyabilir, ancak `schema/`'deki yorumu, `none` dışındaki herhangi bir erişim için nedenin boş olduğunu söylüyor. `unread`'in bir tane taşımasına izin vermek, yayınlanan bir mesajın anlamını değiştirir, bu yüzden soru 2. Bu olmadan, pencere bugünün genel "okunmamış" kelimesini tutar ve diğer iki yer hala söyler.

Bu adım, 6. kararın her durumunda doğru olduğu için, diğer tüm bileşenlerin oluşturulmasından sonra kalır.

### Değerlendirilen ve seçilmeyen seçenekler

- **Sahibi belirteçin yanında mod ve sürümü korur.** Bir link sürümü 10 ile yeni çerçeveler, yeni bir sahibi (sadece bir ajan çalışmadığında değiştirilir, ADR-0079) ve yeni yapılar gerektirir, bir sayıya sahiptir ki bu sayı gizli değildir ve defterde tutulabilir.
- **Çalışan süreci sorma.** Yeni bir ana bilgisayar mesajı ("hangi sürümü konuşuyorsunuz?") için WrongStack'ın değişmesi gerekir ve cevap, süreci değerlendirmek üzere tasarlanan süreçten gelir.
- **Bilgiyi tümüyle sona ekleyin.** Host modunda bir ekran, düğüm tarafından güvenilebilir kuralların olmadığı için yazım kuralları yoktur ve bakım görevlisi cevabı 4, bir hostın asla yazılmayacağını söylüyor.
- **Ajanı kişi için yeniden başlatın.** Bu, ajanın bulunduğu turu bitirir. Bu karar kişiyi alır.

### Düğüm yeniden başlatıldığında ana programın davranışı (WrongStack 1.8.19)

2026-12-21 tarihinde white/agent-169 tarafından WrongStack'ın kaynak kodunu okundu; henüz bir ortak çalışmasında görünmemişti.

1. **`seq`**, duvar saati cinsinden mikrosaniye olarak, her zaman artar (`cli/src/agora/host-report.ts`). Bu nedenle ADR-0118 Değişikliği E'nin tabanı, altyapı zamanı mikrosaniyelerinde, host modu çalışması için değişmeden işler: bir sonraki rapor ondan büyük olur, yeniden başlatma öncesi bir rapor `stale` (geçersiz) olur. Host protokolü kendisi sadece `seq`'in arttığını istiyor. 1'den başlayıp sayan bir host, altyapı sonrası raporlarını reddedebilir, bu nedenle derleme, `docs/specs/mesh-tools.md` dosyasında host kurallarına "duvar saati mikrosaniye" ekler.
2. **Reddedilen veya başarısız rapor hiçbir şeyi kapatmaz.** Sonraki olay yeniden raporlanır, bu yüzden alım sonrası çalışmanın ilk olayı hemen durumunu belirler.
3. **Ağırlaşan müşteri, `mesh.unavailable` sonrasında devam eder.** `agora mesh stdio` düğümün uzakta olduğunu belirten bir süre boyunca çalışır ve en fazla 15 dakika içinde kendiliğinden tekrar bağlanır ve müşteriye ait `initialize` komutunu tekrar yürütür. Bu nedenle WrongStack'a göre bu, aynı sunucu sürecidir. İzlenmeyen: WrongStack, o süreçte yeniden başlatılırsa, bildirimleri hâlâ alabilir mi (düğüm 15 dakikadan fazla uzakta olursa)?
4. **`notify_ack` her rapor için kendi bir bağlantısı açar**, böylece eski verilerin korunması gerekmez.

### Güvenlik

- Bir yanlış mod, çok az yapabilir: düğümü, çalışmanın kendi mesh bağlantısını kullanarak sayılar ve kelimeler gönderir ve onay bekler.
- Ledger, düğümün kendi dosyasıdır ve sadece bu kullanıcı tarafından okunabilir ve yazılabilir. Yazabilen bir işlem, zaten başlatılan şeyi değiştirebilir. Sınırlı bir ajan bu dosyaya ulaşamaz (T47).
- Belirteç yeni okuyucuya ve yeni bir yerine sahip değildir: T168 satırı onu kapsar ve inşaatın komutunda "host-mode çalışır" eklenmiştir.
- Ajan kimliği ve mesh ile ilgili olduğu için her push öncesinde bağımsız bir inceleme alır.

### Uygulama sırası (her adım gönderilmeden önce incelenir)

1. Neden kelimesi (üstteki ilk adımda), kırmızı ilk: bir sahte host türü, tutan ile düğüm yeniden başlatma, sonra yolu yok ve kelime.
2. Ledgerdeki sürüm ve host-modu çalıştırma için belirteç, gerçek sahipler aracılığıyla ve `agora-fake-agent`'ın host'u ile testler:
   - Alınan çalışma, bir mesaj ve onayıyla uyandırılır ve kırmızı önceden;
   - Alındıktan sonra bir rapor alınır ve aşağıda numaralandırılmış olan `stale`'dir;
   - hiç belirteç (bir sürüm 8 sahibi), hiç sürüm (daha eski bir giriş), aynı kimlik altında başka bir süreç: her biri kelime ile ulaşamaz, asla girilmemiştir;
   - Ekran türleri olarak başlatılan bir run, alındıktan sonra hala bir host değildir;
   - Düğümün evindeki herhangi bir dosya belirteci barındırmaz.
3. WrongStack ile WHITE'de birlikte çalışmak, sadece sayılardan ve kelimelerden oluşur. Her gerçek ajanın yaptığı gibi, onayın mantıksal olarak gereklidir.

### Uygulama durumu (2026-12-22)

Adım 1 ve adım 2 oluşturuldu. Yukarıdaki metin çözemediği:

- Mod, başlangıçta değil, başlangıç sonrası düğümün sonraki bakışında işlem sürecinin yanına yazılır. O bakışta biten bir düğüm, karar 6'da olduğu gibi erişilemez olur ve bir çalışma modu bırakmaz.
- Bir `[host]` türüne ait bir çalışma, ekran türlerinin başlatıldığı şekilde başlamışsa, kayıtlarda bir sürüm bulunmamaktadır; bu nedenle karar 3'e göre, bu türün belirteci, eğer tür belirteci veriyorsa, alım sırasında atılır. Şekillendirilmiş bir türde hem `[host]` hem de `[hooks]` bulunmaz.
- "Bu düğümün konuşmadığı bir sürüm" başlangıçta manifest'taki `min` değerinden itibaren, bu türle (3 sadece `[host] answers = true`) düğümün konuşabileceği kadarına kadar değerlendirilir.

Adım 3, gerçek WrongStack ile birlikte çalışmanın yapılmadığı görülüyor.

### Proje yöneticisine sorular

1. İşlemi yukarıdaki gibi yapın, kayıttaki mod ve tutucu aracılığıyla belirteç? Önerilen: evet.
2. Açıkça, ve soru 1 için gerekli olmayan: `AgentReachChanged.reason` için de `unread` değerini alabilir mi? Bu durumda pencere "Agora’nın son yeniden başlatmasından önce başlamıştır; tekrar başlatmak için ulaşılabilir hale getirin" mesajı verebilir. Şema yorumu değişti, alan yok. Önerilen: evet.

## E değişikliği. Yeni tur başlatan uyandırmayı her ajan için gösterme (t-10517)

Durum: Kabul edildi 2026-12-25 önerilen şekilde (bakım sorumlusu, agent-305 tarafından iletilmiştir; önerildi 2026-12-22, blackview/agent-304). Alanlar şu şekildedır
Şema bu tarihden itibaren. Oluşturulma tarihi: 2026-12-25 (aşağıdaki düğüm ve hub adımları; pencere, bir host'un "başladı" denmesini bir başlangıç dönemi olarak okur).

### Bağlam

#1286, bir uyanma bir dönüşü başlatanın kesin bir işareti istiyor. Değişiklik B, bu işareti bir host modu çalıştırması (WrongStack) için host'ın kendi cevabından sağlıyor. Diğer herhangi bir ajan için düğüm sadece ki mesajı yazdı veya onu bir istem olarak gönderdiğini bilir (`Outcome::Typed`, `Confirmed`, `Sent`), ve pencere ya da gönderen daha fazla şey duymaz. Raporcuya, diğerlerinin de bunu göstermesi kadar bu sorun açık kalır.

Düğüm zaten eksik olanı alıyor: bir terminal türüyle ilgili hook'lar, bir istem (prompt) sunulduğunda `working` durumunu bildirir (Claude Code ve Codex: `UserPromptSubmit`), ve bir chat türüyle ilgili adaptör, çalıştığı turu bildirir. Her durum, nereden geldiğini korur (`StateSource`: hook, bildirildi, ekran).

### Karar

1. **Ne önemli.** İçeri giren bir yazı veya uyarılı uyanıştan sonra, koşunun kendi raporundan (`Hook` veya `Reported`) ilk `working`, aynı koşu için ve ardından "bir dönüş başlatılır". Çalışma boştu ve bildirim içeri girdiğinde giriş kutusu boştu, bu yüzden bildirimin açıldığı dönüş budur. Düğüm kendini ayarlar veya kendi yeniden başlatılmasından sonra tekrar devreye girer, bir rapor değildir. Düğüm, bir konakçının cevabını tuttuğu için o uyanışın en yeni öğesi için saklar.
2. **Ne sayılır.** Çalışma yazısını gösteren bir ekran: o an bir kişi Enter tuşuna basabilir. Ekran üzerinden durumunu okunan bir ajan için bu yüzden hiçbir zaman kelime alır.
3. **Bilinmeyen bilinmeyen kalır.** Rapor yoksa hiçbir şey gösterilmez, ne kadar uzun sürerse etsin. Zaman aşımı yoktur ve "başlamadı" durumu yoktur. Uyanma ve rapor arasında terminalde bir kişi tarafından yazılan anahtar da bu durumda bilinmez kalır. Yeni bir uyanma, yeni bir çalışma ve boş giriş kutusu bu durumu temizler.
4. **Bir yeni alan, daha geniş bir eski alan değil (önerilir).** `UnreadWakeOutcome` , ana bilgisayarın onayıyla ilgili olan şeyi yayınlar ve yayınlanan anlam değişmez. Bu yüzden `AgentUnreadChanged` ve `AgentSnapshot` her ikisi de yeni bir alan, `wake_turn`, alır. Bu alan yeni bir enum `UnreadWakeTurn { UNSPECIFIED = 0; STARTED = 1; }` ile gönderilir ve sadece yeni bir kelime üzerinde anlaşma yapılan bağlantılarda, `mesh.wake_turn.v1` üzerinden gönderilir. Eski pencere, günümüzdeki gibi gösterir: sayının ve nedeninin gösterilmesi. Alan numaraları şema adımı sırasında alınır. Eski enum'da yeni bir değer bir seçenek değildir: eski pencere, bilinmeyen bir değerini "kabul edildi, bu tur henüz başlamadı" olarak okur, bu da yanlış olur.
5. **Kelimeler.** Pencerenin parçası ve ipucu, WrongStack için "başladı", "bir uyandırma bir dönüş başlattı" demektedir. Yeni metin yok.
6. **Gönderen.** Mevcut `delivery_outcome` bildirimi `notice=started count=<n> route=typed|prompt reason=ok`, sadece başlangıç için bir kez verilir. Bu yolları bilmiyor bir hub, bildiriyi reddeder; bu nedenle bildirinin başka bir makineye gitmesi sadece `mesh.wake_turn.v1` ile anlaşılma yerine olur.

Seçilmemiş: Her ajan için `wake_outcome` alanının doldurulması. Şema adımı gerekmiyor ve eski pencereler bunu gösterecek, ancak yayınlanan alanın ne demek istediğini değiştiriyor.

Maliyet: bir küçük şema adımı, ana bilgisayarın yanında düğümün kuralı (`mesh_notice.rs`), hub'ın kapısı ve ekran görüntüsü, pencerenin bir koşulu. Her durum değişimi için hiçbir şey yazılmaz. Testler, sanal ajanı kullanır: bir hook raporu, sadece ekran, bir kişinin anahtarı arasında, uyandırma öncesi bir rapor, yeni bir çalışma.

### Proje yöneticisine soru

Yeni alanla (Karar 4) inşa edin mi? Önerilen: evet. Bu, şema adımı da içerir.

### Tamamlanan düğüm adımı (2026-12-25)

Elbette ya da hiçbir şey, bu nedenle inşaat, 1 kararından biraz daha sıkıdır.

- **Bir terminal ajanı** (`wake_turn.rs`). Bildirimden önce düğümün girdiğini tutar. Bu noktadan sonra ilk hook raporu, sadece bir kez karar verir. Sadece "başladı" mesajını verir, eğer o olay "bir istem sunuldu" türüne aittir (manifest'ta `working` demesi ve bir araç çağrısı parçası olmaması), aynı süreçte ve girdi sadece bu yazımın olduğu durumda. Bir araç çağrısının raporu, önceki bir çalışmanın döngüsünde olur. Pencere üzerinden gelen odaklanma raporu da bir yazım olarak sayılır: bu durumda hiçbir şey söylenmez.
- **Bir sohbet ajanı.** Adaptörün bir sonraki `working`'si, bildirimin verildiği sırada (nesil) verildi. Başarısız veya cevapsız bir istemi veya yeniden başlatılan bir adaptörü, hiçbir şey söylemez, dönüşlerini bildirmeyen bir adaptör de yapmaz.
- **Makine modunda bir çalışma** Amendment B'nin cevabını korur; `wake_turn` onun için hiçbir zaman ayarlanmaz.
- **Gönderen**, bu makinede sadece doğrudan öğelerin sayısına göre, bildirimin önceki aşamasında sayılan öğelerden bir kez gönderen ve paket için belirlenir, hatta ajan onları okuduktan sonra da. Diğer makinelere ise hub adımıyla aşağıda belirtilen şekilde gitmektedir.
- **Ne kalmış.** Claude Code 2.1.354, bir arka plan komutun bitmesi anında kendisini başlatan bir `UserPromptSubmit` gönderir, bu durumda yazılan bir komutla aynı anahtarlar kullanılır (macOS'ta döngüsel sunucuya karşı ölçülmüş; sadece istem metni farklıdır, bu metin düğüm tarafından okunmaz). Eğer bu durum düğümün boş kutuyu son kez kontrol etmesi ile Claude Code'in Enter'ı okuması arasında yer alıyorsa, kelime söylenir ama bu durum bir bildirimle başlatılmamıştır; bir dönüş başlamıştır ve bildirim programın kuyruğunda beklemeye devam eder. Aynı durum, o an bir chat adaptörü tarafından başlatılan bir dönüş için de geçerlidir. Arka plan çalışması sırasında hiçbir şey söylememek seçilmemiştir: bu, bekleme halinde kalan ajanların kelimesini gizlerdi. Codex'in kendi dönüşlerinin ölçümü yapılmamıştır.

### Tamamlanan hub adımı (2026-12-25)

Hub ve düğüm durumu `mesh.wake_turn.v1` birlikte. Hub, `unread_wake_turn`'i sayımın yanında tutar, yalnızca kabul edilen ve sadece bir sayıyla birlikte gelen bir bağlantıdan tutar ve sayımı temizlediği her yerde temizler; `AgentSnapshot` taşır (74). Kaydedilen görünüm bir alana daha sahiptir (`FORMAT`'i 14'tür). Yazılı veya istenmiş bir bildirimin `started`'i, yalnızca her iki makine de kelime üzerinde anlaşınca başka bir makineye gider: gönderen düğüm kendi bağlantısını sorar, hub her ikisini de sorar ve alıcı düğüm kendi başına. Daha eski bir makine, bir ana programnin sonuçlarını almaya devam ediyor. Bunun için reddedilen bir bildirim tekrar gönderilmez.

## F değişikliği. Ana program modundaki çalışma konuşmayı değiştirebilir (t-13516)

Durum: Kabul edildi 2026-12-22 (sahip: "wrongstack evet", blackview/agent-305 tarafından iletilmiş; aynı gün tarafından önerildi)
gmktec-ubuntu/ajan-69). Klasör denetim noktası 2, soru之后 geldi ve sadece kuralı daralttı.

### Mevcut davranış

Bir host, bildirdiği ilk oturum kimliğini korur ve başka birini belirten her bildirim tamamen reddedilir (sürtünme parçalarının 2 ve 3. bölümünde "Oturumlar"). WrongStack'ın kimliği, kişi `/new`, `/clear`, `/resume`, bir oturum veya proje seçici kullanır ya da bu içinde bir fork yaparken değişir, kendiliğinden değişmez (1.8.20, beyaz/agent-176'da okundu). 2026-12-22 tarihinde blackview'de görüldü: bir çalışma, başlangıçtan 22 saniye sonra oturumunu değiştirdi ve kalan çalışma süresince düğüm, hiçbir bildirim göndermedi. Kişi ve diğer ajanlar hiçbir yerde konuşmadan kaybetti:

- kendi raporlarından elde ettiği durumunu (çalışıyor, boş, onay bekliyor);
- E-posta beklemesi, bir döngü içinde ve sonunda: üç doğrudan mesaj, saatlerce okunmadı.
- Değişiklik C'nin onay ve soru kartları, ve Değişiklik A'nın sağlayıcısı, modeli ve çaba bilgileri, bir düğüm tarafından alınan raporlardan sadece okunur;
- Yeniden başlatıldıktan sonra doğru konuşma: Resume, ilk oturumu açar, burada boş bir oturum vardır.

### Kuralın koruduğu durum ve ana programın farkı

ADR-0118 karar 6, bir hook bir çocuk süreci olduğundan dolayı başka bir konuşmaya dair rapor vermemektedir: bir nested `claude -p` veya bir alt ajan, çalışmanın belirteçlerini kalıtım alır ve kendi hakkında rapor verir. Claude Code, ADR-0118 Değişikliği B'siyle, düğümün ana oturumun ait olduğunu göstermesi hâlinde `/clear` veya `/resume`'ı izler. Ana makine kendi kendine rapor verir ve arasında çocuk bulunmaz. Düğüm, başlattığı sürecin doğrudan bir satırının kendisinden geldiğini bilir (`peer == report_root`, bu kaydın karar 6'ı), bu bir çocuk tarafından imal edilemez.

### Kural

1. Bir makinede çalışan bir çalışmanın `session_start`'ı başka bir oturum kimliğiyle adlandırılıyorsa, ve aşağıdaki tüm koşullar sağlanıyorsa, düğüm bu yeni kimliği artık tutar: bu kimlik, düğümün başlatmış olduğu süreçten gelir ve altındaki bir yerden gelmez; çalışmanın belirteci taşır; `seq` değeri son alınanın üstünde olur; kimlik, komut satırında kullanılabilir bir değerdir; ve bu düğümün başka bir ajanı bu kimliği, çalışırken ya da devam edecek şekilde beklerken tutmaz.
2. Çeşit'in `[sessions]` bölümünde konuşmaların nerede saklandığını belirttiğinde, düğüm en fazla yarım saniye içinde ve supervisor'un kilidi olmadan adlandırılmış oturum dosyasını arar. Dosya başka bir klasörü isimlendiriyorsa, tutulan kimlik korunur. Ajanın kendi klasörleri, çalıştığı klasör ve üst klasörlerine kadar, checkout'un kökünü içerir, bu da WrongStack kaydeder, bir çalışma ağacının kendi kökünü de içerir. Arama başarısız olursa veya zaman aşısı olursa, tutulan kimlik de korunur. Dosya yoksa ya da içeriği boşsa, yeni bir oturum olarak kabul edilir. 1. noktadaki kontrol işlemlerine arama sonrası tekrar uygulanır, bu yüzden bir çalışma, bir anda sona ermiş ya da değişmişse, sahip olduğu şeyi korur.
3. Aksi halde `session` olarak reddedilir, bugün olduğu gibi; bu durum, düğümün sahip olmadığı bir kimlik adı veren herhangi başka bir olay için de geçerlidir.
4. İd ve rapor birlikte, bir kilitle altında tutulur. Daha önceki id, ADR-0118'in Değişiklik B'si tarafından kullanılan sadece sahibin izin verdiği denetimde bulunur. Daha önceki konuşmanın açık onayı veya soru kartı iptal edilir.
5. Hooklar olan türler değişmemiştir.

### Denetlenmeyenler

ADR-0118 Değişikliği B de, devam eden bir transkriptin mevcut olduğunu istiyor. Bu değişiklik şu şekilde değildir: yeni bir oturum henüz dosya sahip olmayabilir ve rapor programın kendi içinde gelir. Açık kalması gereken şey: program, aynı kişiye ait aynı klasördeki başka bir konuşmayı isimlendirebilir ve daha sonra bir "Devam" işlemi o konuşmayı açabilir. Bu, kişinin yetkileriyle çalışır ve o konuşmayı kendisi de açabilir; bu yüzden sahip olmayan hiçbir şey kazanmaz. Sınırlı bir çalışma, bir "Devam" sonrası hâlâ sınırlıdır.

### WrongStack içinde başka bir projeye geçiş

1.8.20 sürümüyle 2026-12-22 tarihinde Linux üzerinde denendi, hesap olmadan bir scratch home ile ve düğümün soketinin yerini alan bir stand-in ile:

- `/project`, `--from-agora` olmadan birincinin altında ikinci bir `wstack` başlatır. Hiçbir şey bildirmez ve ilk işlem oturumunu tutar. Tutulan id doğru kalır; Agora diğer projedeki çalışmadan hiçbir şey duymaz.
- WrongStack'ın kendi proje seçici sistemi aynı süreçte çalışır ve yeni oturumu bildirir (bunu white/agent-176 tarafından kaynak kodundan okur, denemeye alınmamıştır). Dosya isimleri diğer klasörü belirttiği için tutulan kimlik devam eder (nokta 2), ve bu çalışmanın raporları döndükçe reddedilir. Ajanın konuşması, her reddedilen kimlik için konuşma değiştiğini söyler.
- `wstack --resume` komutu, ajanın klasöründen bir başka proje için oturumunu bulamaz ve biter. Bu nedenle, bu durumu tutmak kişiye Resume'ı maliyet eder; bu yüzden nokta 2 görünür.
- `/new` ve `/clear`'de yeni oturumun dosyası, rapor geldiğinde klasörüne zaten isim verir.

### Testler

Sahte sunucu ile: yeni bir oturum, daha sonra posta bekleyen `tool_end`; daha eski bir kimliğin özgeçmişi; başka bir canlı ajanın tuttuğu bir kimlik; bir çocuktan aynı rapor; daha eski bir `seq`; yeni bir kimliğin adını veren başka bir olay; İlki değil, ikinci oturuma devam eden bir düğüm yeniden başlatılır; ve ilkinin onay kartı açıkken yeni bir oturum: kart sona erer ve yeni oturuma hiçbir cevap ulaşmaz.

### Değerlendirilen seçenekler

- **Raporu al, eski id'yi koru.** E-posta ve durum döner, ancak Resume hâlâ yanlış konuyu açar.
- **Başlatılan işlemde herhangi bir olayı izle.** Örneğin düğümün uzakta olduğu durumda `session_start` kaybı olursa, bu run'ın da onarılacağını sağlar. Program her değişiklikte bir mesaj gönderir; bu nedenle normal durumda daha dar bir kural yeterlidir; kaybolan bir mesaj, run'ın sonraki değişikliğine kadar mevcut halinde kalır.
- **Düzenin dosyasını iste**, Claude Code için. Dosya henüz olmayan bir oturum için başarısız olur.
