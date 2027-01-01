# Web penceresi için eklenti paneli yazma

Bir **eklenti** web penceresine ve masaüstü uygulamasına bir ile dört arasında panel ekler.
Her panel yerleşik paneller gibi bir bölmede, yalıtılmış bir çerçevede gösterilir.
Eklenti izin verdiğiniz verileri okur ve kendi bölmesinde gösterir.
İzin verirseniz panel açabilir, bir ajanı öne getirebilir veya gönderilmemiş bir mesaj taslağı hazırlayabilir; bunu yalnızca bölmesinde tıkladığınızda veya bir tuşa bastığınızda, komutlarından birini çalıştırdığınızda ya da terminalde eşleştiği bir metne tıkladığınızda yapabilir. İstek yanıtlayamaz, talimat gönderemez, bir şey başlatamaz, durduramaz veya terminale yazamaz.
Ayar ya da tema değiştiremez, imza atamaz. Ağ bağlantısı kuramaz. Fetch, WebSocket, WebRTC kullanamaz veya başka bir kaynaktan dosya alamaz.
Çalıştırdığı her şey paketinde bulunur.

## Eklentinin konumu

Komut paletinde (Ctrl K) **Eklentiler** bölümünü açın. **Dosyadan yükle…** ile paketi seçin, görebileceği verilere izin verin ve **Eklentiyi ekle** seçeneğini kullanın.
Eklenti yalnızca bu tarayıcıda tutulur ve **geliştirme** etiketi alır. En fazla dört eklenti yükleyebilirsiniz.
Bölmede **⋯ → Göster…** menüsünü açıp eklentinin panelini seçin. Chrome ve Edge ziyaretiniz boyunca dosyayı izler.
Değişen dosya kontrolleri geçerse panel yeni dosyayla yeniden başlar. Yeni bir yetenek eklenmişse önce onayınız gerekir.
Kontrol başarısız olursa önceki sürüm çalışır ve bölmede nedeni görünür.
Pencereyi eklentisiz açmak için adrese `?safe` ekleyin veya Ctrl+Alt+Shift+S tuşlarına basın (Mac’te ⌘⌥⇧S).

**Eklentiler** bölümünde **Neleri görebilir ve yapabilir** ile izinleri değiştirin.
**Kaldır** eklentiyi tekrar sormadan bu tarayıcıdan hemen kaldırır. Var olan eklentinin paketini yüklediğinizde eskisinin yerini alır ve izinleri yeniden sorulur.
Agora sahibinin kurduğu eklentide önce **Bak**, ardından **Göstermeyi bırak** görünür. **Kaldır** seçeneği yoktur.
Sahip, Agora’nın çalıştığı makinede `agora hub plugin add FILE` ile herkes için eklenti kurabilir.
Listelemek için `agora hub plugin list`, kaldırmak için `agora hub plugin remove ID` kullanın.
Kurulum için paket dosyası gerekir. Klasör kabul edilmez. Önce `agora plugin check FILE` ile paketi denetleyebilirsiniz.

## Paket

En fazla 2 MiB büyüklüğündeki tek JSON dosyasında tanım dosyası ve diğer dosyaların her biri base64 biçiminde yer alır.

```json
{ "agora-plugin-bundle": 1, "files": { "agora-plugin.json": "BASE64", "panel.js": "BASE64" } }
```

- Dosya adları en fazla 100 karakter olabilir. Klasör veya `..` içeremez ve noktayla başlayamaz. Tanım dosyası dışında en fazla 64 dosya ekleyebilirsiniz.
- İzin verilen uzantılar `js`, `css`, `json`, `txt`, `png`, `jpg`, `jpeg`, `gif`, `webp`, `svg`, `woff` ve `woff2` olarak belirlenmiştir.
- Tanım dosyasının `files` alanında kendisi dışındaki tüm dosyalar SHA-256 değerleriyle (küçük harfli onaltılık biçimde) listelenir.
  Listede olmayan bir dosya, listedeki bir dosyanın eksikliği veya yanlış özet tüm paketin reddedilmesine yol açar.

## Tanım dosyası `agora-plugin.json`

| Alan | Kural |
| --- | --- |
| `id` | Küçük harfler, rakamlar ve `-` kullanılabilir. En fazla 40 karakterdir. |
| `name` | Tek satır, en fazla 60 karakter. |
| `version`, `min_agora` | `x.y.z` biçimini kullanın. Sürümü `min_agora` değerinden eski olan pencere eklentiyi reddeder. |
| `author` | Tek satır, en fazla 100 karakter. |
| `licence` | Zorunludur. En fazla 60 karakterdir. |
| `panels` | 1–4 `{ "id", "kind", "name" }` kaydı yazın. `id` küçük harfli ve en fazla 20 karakterdir. `kind` için `global` (varsayılan) veya `tool` (ajan klasörüne bağlı) kullanın. `name` isteğe bağlıdır. |
| `capabilities` | Aşağıdaki listelerden istenen okuma ve işlem yetenekleridir. Bilinmeyen ad paketin reddedilmesine yol açar. |
| `commands` | `commands.add` ile birlikte bulunmalıdır. Yalnızca biri varsa paket reddedilir. 1–16 `{ "id", "name", "panel" }` kaydı yazın. `id` harfle başlar, küçük harf, rakam ve `-` içerebilir, en fazla 32 karakterdir. `request`, `approval`, `approve`, `deny` veya `allow` olamaz. `name` tek satır ve en fazla 60 karakterdir. `panel` eklentinin panellerinden biridir (varsayılan ilk panel). |
| `links` | `links.handle` ile kullanılan terminal metni desenleridir. Her kayıtta `id`, `pattern`, hedef `panel` kimliği ve deseni inceleyen kişiye gösterilen `label` bulunur. |
| `entry` | Çalışacak tek betiktir. `files` içinde listelenen bir `.js` dosyası olmalıdır. |
| `files` | Diğer tüm dosyaları SHA-256 değerleriyle içerir. |

Tanım dosyasının hiçbir yerinde başka alan kabul edilmez.

## Yetenekler

Her yeteneğe ayrı izin verirsiniz. Varsayılan olarak hiçbiri açık değildir. Aşağıdaki yetenekler yalnızca veri okur.

| Yetenek | Yanıt |
| --- | --- |
| `agents.read` | Her ajanın kimliği, adı, türü, durumu, makinesi, projesi ve kapalı olup olmadığı |
| `usage.read` | Her ajanın token sayısı, bağlam yüzdesi, başlangıçtan beri geçen süre ve tüm ajanların toplam token sayısı |
| `tasks.read` | Her projenin paylaşılan görevlerinin kimliği, başlığı, durumu ve sahibi |
| `changes.read` | Bağlı ajanın değiştirdiği dosyalar ve fark satırları |
| `chat.read` | Bağlı ajanın gizli bilgileri maskelenmiş en yeni 200 kaydı |
| `theme.read` | Pencere temasının açık veya koyu oluşu ve renk değerleri |
| `pane.context` | Bölmenin kimliği, türü, neyi izlediği ve bağlı ajanın kimliği ile adı |

Aşağıdaki yetenekler pencereyi etkiler. İlk üçü yalnızca eklenti bölmesinde tıkladıktan veya bir tuşa bastıktan ya da eklentinin bir komutunu çalıştırdıktan hemen sonra kullanılabilir. Komut, iki saniye içinde tek bir işleme izin verir.

| Yetenek | İşlevi |
| --- | --- |
| `pane.open` | Eklentinin bir panelini yanındaki yeni bölmede açar veya onu gösteren bölmeyi öne getirir. |
| `agent.focus` | Ajanı seçimi izleyen bölmede, ajanı gösteren bölmede veya yandaki yeni bölmede öne getirir. |
| `prompt.prepare` | Okuyup göndermeniz için sohbet ajanının kutusuna mesaj yazar. Mesajı gönderemez. |
| `commands.add` | `commands` listesini komut paletine ekler. Komutları paletten çalıştırabilirsiniz. Kısayol atamak için **Ayarlar → Klavye** bölümünde komutun yanındaki **Değiştir** düğmesine basın. |
| `links.handle` | Eşleşen terminal metnine tıkladığınızda panel açar. |

## Terminal metninden eklenti paneli açma

Bağlantı desenlerini inceledikten sonra hem bu tarayıcıya yüklediğiniz geliştirme eklentilerinde hem de Agora’da kurulu eklentilerde terminal bağlantılarını kullanabilirsiniz.

1. **Eklentiler** bölümünde geliştirme eklentisi için **Dosyadan yükle…**, Agora’da kurulu eklenti için **Bak** seçeneğini kullanın.
   Etiketleri ve desenleri inceleyin. Örneğin Terminal ticket örneğinde (`apps/web/plugins/terminal-link`) `ENG-[0-9]{1,6}` deseninin etiketi **Ticket number** olarak görünür.
   Bu desen `ENG-` ardından bir ile altı arasında rakamla eşleşir.
2. **Terminalde eşleşen metni eklentinin paneline açılan bağlantılara dönüştürmek** seçeneğini işaretleyip kaydedin.
3. Masaüstü terminalinde işaretçiyi `ENG-123` üzerine getirin. Noktalı alt çizgiyi, eklentinin adını ve **Ticket number** etiketini göreceksiniz.
   Paneli açmak veya öne getirmek için tıklayın. Panelin `agora.onLink((text, patternId) => …)` işlevi yalnızca tıkladığınız metni (`ENG-123`) ve desen kimliğini (`ticket`) alır.

HTTP ve HTTPS bağlantıları önceliklidir. İki eklenti eşleşirse **Eklentiler** listesindeki izinli ilk eklenti kullanılır.
Bağlantıları kapatmak için **Neleri görebilir ve yapabilir** bölümünde iznin işaretini kaldırıp **Kaydet** seçeneğini kullanın.
Güvenli kip de bağlantıları kapatır. **Eklentiler** terminal bağlantısı desenlerini incelemenizi isterse **Yeniden bak** seçeneğini kullanın.
Desenleri inceleyip izin verene kadar bağlantılar kapalı kalır.

## Betik

Çerçevedeki giriş betiği `agora` nesnesine erişir.

- `agora.read(cap)` tek yanıt veren bir Promise döndürür. Reddedilirse `Error` iletisinde `not-granted`, `unknown-capability`, `unavailable` veya `too-many` bulunur.
- `agora.watch(cap, onData, onError)` hemen ve ardından her değişiklikte yanıt verir. Aynı anda en fazla 16 izleme olabilir. Dönen işlev izlemeyi durdurur.
- `agora.file(name)` paketteki bir resmin veya yazı tipinin `blob:` adresini verir.
- `agora.onCommand(fn)` ile kaydedilen `fn(commandId)` yalnızca komutun paneli görüntülenirken, komutu paletten veya atadığınız tuşla çalıştırdığınızda çağrılır.
  Sonraki 2 saniyede eklenti bölmesinde tıklama olmadan aşağıdaki işlemlerden birini bir kez yapabilir.
- `agora.open(panel, agentId)`, `agora.focus(agentId)` ve `agora.prepare(agentId, text)` birer Promise döndürür.
  Pencere işlemi tamamladığında sonuç `null` olur. Ret nedenleri `not-granted`, `no-gesture`, `busy`, `unavailable`, `no-room`, `too-fast`, `bad-text` veya `too-long` olabilir.
  İşlevleri bölmenizdeki tıklama veya tuş olayından çağırın. Her etkileşimde bir, saniyede en fazla bir işlem yapabilirsiniz.
  `tool` paneli ajan kimliği gerektirir. `global` paneli kimlik almaz. Kimliği `agents.read` veya `pane.context` üzerinden almalısınız.
  `prepare` için kutusu boş bir sohbet ajanı ve en fazla 4.096 karakterlik metin gerekir. Metin gizli karakter içeremez, `/`, `!` veya `#` ile başlayamaz.
  Metni siz okuyup gönderirsiniz. Pencere eklenti adına talimat göndermez, tuşlara basmaz veya isteği yanıtlamaz.
- `agora.granted`, `agora.plugin`, `agora.panel` ve `agora.scheme` değerlerine de erişebilirsiniz.

Ajan adlarını başkaları yazdığı için görüntülerken `textContent` kullanın. `innerHTML` kullanmayın.
Yalnızca giriş betiği çalışır. Tüm kodu bu betikte birleştirin. Saniyede 20 mesajı aşan iletiler atılır.
Çok fazla ileti çerçeveyi durdurur. Hatalı biçimdeki tek bir ileti bile çerçeveyi hemen durdurur.

## Oluşturma, denetleme ve paketleme

`agora plugin new ID` eklenti kimliğini taşıyan bir klasör oluşturur. Klasörde tanım dosyası, `panel.js`, `panel.css`, README ve
`agora` ile her yeteneğin yanıt türlerini tanımlayan `agora-plugin.d.ts` bulunur.
`panel.js` içindeki `// @ts-check` düzenleyicinin her çağrıyı denetlemesini sağlar.
`agora plugin pack FOLDER` klasörü paketler. Tanım dosyasındaki özetleri güncellemek için `--write-hashes`, dosyalar her kaydedildiğinde yeniden paketlemek için `--watch` ekleyin.
`agora plugin check PATH` pencerenin kontrollerini klasöre veya pakete uygular. Reddedildiğinde kod (`hash`, `unlisted`, `manifest`, `not-a-file` vb.) ve dosya veya alan gösterilir.
`README.md` ve `agora-plugin.d.ts` pakete girmez. Paket kaynak klasörün içine yazılmaz.
Örneğin önce `agora plugin new agents-list`, ardından `agora plugin pack agents-list --out agents-list.json --write-hashes --watch` çalıştırın.
Pencerede `agents-list.json` dosyasını yükleyin. `agora plugin check agents-list.json` pencerenin neleri reddedeceğini gösterir.

Elle paketlemek için tüm dosyaları tek klasöre koyup aşağıdaki betiği orada çalıştırın.
Betik önce her dosyanın özetini tanım dosyasına, ardından paketi `agents-plugin.json` dosyasına yazar. `names` içinde tanım dosyası dışındaki tüm dosyaları listeleyin.

```sh
python3 - <<'EOF'
import base64, hashlib, json, pathlib
names = ["panel.js"]
read = lambda n: pathlib.Path(n).read_bytes()
manifest = json.loads(read("agora-plugin.json"))
manifest["files"] = {n: hashlib.sha256(read(n)).hexdigest() for n in names}
pathlib.Path("agora-plugin.json").write_text(json.dumps(manifest, indent=2) + "\n")
files = {n: base64.b64encode(read(n)).decode() for n in ["agora-plugin.json", *names]}
pathlib.Path("agents-plugin.json").write_text(json.dumps({"agora-plugin-bundle": 1, "files": files}))
EOF
```

Agora kaynak kodunun bulunduğu dizinde `node scripts/pack-plugin.mjs FOLDER --out FILE --write-hashes` aynı işlemi yapar ve klasörü pencereyle aynı kurallara göre denetler.

## Örnek

Ajanları ve durumlarını listeleyen panelin `panel.js` dosyası aşağıdadır.

```js panel.js
var list = document.createElement('ul');
document.body.append(list);
agora.watch('agents.read', function (data) {
  list.replaceChildren();
  data.agents.forEach(function (a) {
    var li = document.createElement('li');
    li.textContent = a.name + ': ' + a.state;
    list.append(li);
  });
}, function (e) {
  list.textContent = 'Not allowed: ' + e.message;
});
```

`agora-plugin.json` dosyasındaki özet yukarıdaki `panel.js` dosyasına aittir.

```json agora-plugin
{
  "id": "agents-list",
  "name": "Agents",
  "version": "0.1.0",
  "author": "Me",
  "licence": "MIT",
  "min_agora": "0.3.0",
  "panels": [{ "id": "list", "kind": "global" }],
  "capabilities": ["agents.read"],
  "entry": "panel.js",
  "files": { "panel.js": "408cd8c21c7954f58d19770d608c7848234aebe2769bd9e652f34599e8eef89c" }
}
```
