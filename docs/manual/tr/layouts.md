# Yerleşim dosyasında bölmeleri düzenleme

**Yerleşim**, ekranı ayıran bölünmeleri, sekme gruplarını ve bölmeleri ağaç yapısında tanımlayan bir JSON dosyasıdır.
Web penceresi ve terminal istemcisi aynı dosyayı okuyup yazabildiğinden birinde oluşturduğunuz yerleşimi diğerinde açabilirsiniz.

## Dosyanın konumu

- **Terminal istemcisinde** kaydettiğiniz her yerleşim Agora klasöründe (`$AGORA_HOME`, tanımlı değilse `~/.agora`) `layouts/NAME.json` olarak tutulur.
  Dosya adı gizli olmamalı, 60 karakteri geçmemeli ve `/ \ : * ? " < > |` karakterlerini içermemelidir. En fazla 50 yerleşim listelenir.
  `agora tui` içinde komutları açın (Alt+K veya ajan listesinde Ctrl K) ve **“NAME” yerleşimini kullan** seçeneğini seçin.
  Geçerli yerleşim aynı yerdeki `tui-layout.json` dosyasında saklanır. Bu dosyayı istemci yazar. Elle değiştirmeyin.
- **Web penceresinde** üst çubukta **⋯ → Yerleşim → Diğer → İçe aktar…** yolunu izleyin. Dosyanın içeriğini yapıştırın veya dosyayı seçin.
  Aynı menüdeki **Dışa aktar** aynı biçimdeki `layout.json` dosyasını indirir.

İçe aktarılan dosya yerleşim değilse pencere ilk hatalı alanı veya dosyanın fazla derin iç içe olduğunu belirtir.

## Pencerede bölme açma

Ajanın bölme başlığında, varsa projesi, makinesi ve Git dalı görünür. Dar bölmede veya telefonda bu bilgiler
ikinci satıra geçer. Bir ajan seçtiğinizde seçimi izleyen bölme öne gelir.
Seçimi izleyen bölme yoksa ajan odaktaki bölmede açılır.

32 bölme açıkken yenisini açmak için bir bölme kapatın. Liste **En uzun süredir kullanılmayanlar önce** sırasındadır.
Önerilen bölmede **Önce bu kapanır** yazar. Bunu kullanmak için **Bunu kapat ve aç** düğmesini seçin veya başka bir bölmeyi kapatın.
Öneri; yanıt bekleyen istekleri, gönderilmemiş taslakları ve kaydedilmemiş düzenleme içerebilecek görünümleri atlar.
Uygun bölme yoksa kendiniz seçin. Bölmeyi kapatsanız da ajan çalışmaya devam eder.

## Dosya biçimi, sürüm 1

```
Layout = { "version": 1, "root": Node }
Node   = Split | Tabs | Pane
Split  = { "type": "split", "direction": "row" | "column", "ratios": [number, ...], "children": [Node, ...] }
Tabs   = { "type": "tabs", "active": number, "children": [Pane, ...] }
Pane   = { "type": "pane", "id": string, "panel": string, "bind": Bind }      ("id" ve "bind" isteğe bağlıdır)
Bind   = { "agent": "MACHINE/AGENT_ID" } | { "follow": "attention" } | { "follow": "selection" }
```

- `row` alt öğeleri yan yana, `column` üst üste yerleştirir. `ratios[i]`, `i` numaralı öğenin payıdır.
- Sekme grubu `active` numaralı bölmeyi önde gösterir. Numaralar 0’dan başlar.
- Bir bölme tek bir **panel** gösterir. `id` yerleşimde benzersiz olan kısa bir addır. Eksikse veya yinelenmişse okuma sırasında yenisi verilir.
- `bind.agent` ajanın Agora’daki anahtarıdır. Makine kimliği, `/` ve ajan kimliğinden oluşur (`laptop/agent-1`).
  `follow: "attention"` sizi bekleyen sonraki ajanı, `follow: "selection"` ajan listesinde seçtiğiniz ajanı gösterir.

| Panel | Gösterdiği içerik |
| --- | --- |
| `fleet` | Ana ekranda önce sizi bekleyenler, ardından tüm ajanlar |
| `agent` | Bağlı ajanın terminali veya sohbeti |
| `terminal` | Bağlı ajanın terminali |
| `conversation` | Bağlı ajanın sohbeti |
| `agent-tasks` | Bağlı ajanın proje panosundaki görevleri; ajanın kendi penceresinden açılır |
| `approvals` | Yanıtınızı bekleyen istekler |
| `changes` | Bağlı ajanın değiştirdiği dosyalar ve farkları |
| `files` | Bağlı ajanın klasörünün salt okunur ağaç görünümü |
| `manager` | Bağlı ajanın klasörü için salt okunur dosya yöneticisi |
| `tasks` | Paylaşılan görevler |
| `messages` | Ajanlar arasındaki mesajlar |
| `usage` | Token, bağlam ve süre bilgileri |
| `map` | Agora’nın, makinelerin, ajanların ve aralarındaki mesajların canlı haritası. Web ve masaüstü penceresinde ayrıca 3B kampüs |
| `preview` | Makinelerinizden birinde açtığınız portta çalışan, ajana ait yerel web uygulaması, kendi çerçevesinde (macOS, Windows ve Linux masaüstü uygulamasında uygulamanın içinde açılır; web penceresinde ya da uygulama açamadığında tarayıcınızda) |
| `theme` | Tema düzenleyicisi (web penceresi) |
| `empty` | Seçim ekranı |

İstemci tanımadığı paneli korur ve yerinde bir açıklama gösterir. Yerleşim açılmaya devam eder.
Terminal istemcisi `terminal`, `agent`, `approvals`, `fleet`, `messages`, `map`, `usage`, `tasks`, `changes`, `conversation`, `files`, `manager` ve `empty` panellerini gösterir.
`empty` öncesindeki sekiz panel salt okunur metin olarak gösterilir. Diğerlerini görmek için pencerede açmanız istenir.

## Önizlemeler ve geliştirme sunucuları

Önizleme, uygulamaya kendi makinesinde `localhost:<port>` olarak ulaşır ve istekleri, tarayıcıda da masaüstü uygulamasında da,
Agora'nızın önizleme adresini köken (origin) olarak taşır. İsteğin nereden geldiğine bakan bir geliştirme sunucusu bu kökeni
reddedebilir. Next.js'te hiç bağlanmayan bir anında yenileme (sayfa açılır ama değişiklikler siz yenilemeden görünmez) bunu gösterir:
Agora'nızın makine adını `next.config` içindeki `allowedDevOrigins` listesine ekleyin. Önizlemeyi açtığınız cihaza güvenmeyen bir
makine onu reddeder; o makinede `agora wing trust --from-hub` çalıştırıp cihazı onaylayın.

**Önizleme** bölümünde öğe seçerken Esc tuşuna basarsanız aynı oturumda **Son not · Kopyalamak için seçin** ile
notu kopyalayabilirsiniz. Yeni seçim boş bir notla başlar. Saklanan metni silmek için **Notu unut** seçeneğini kullanın.

## 3B ofis

**Ofis** bölümünde istekleri **Az önce** listesinde bulabilirsiniz. Geçmiş simgesi ve **Daha önce sordu** ifadesi
geçmiş bir isteği gösterir. **Sizi bekliyor**, önceki isteğini yanıtlamış olsanız bile ajanın şu anda yanıt beklediği
anlamına gelir.

Soldaki **Ofis** seçeneğini açın. İlk açılışta masaüstünde **3B**, telefonda **Plan** görünür. İkisi de son seçiminizi ayrı ayrı hatırlar. Düz görünüm için **Harita**’yı seçin.
Komut paletinde **Harita** veya **Map** yazarak da **Ofis**’i bulabilirsiniz. Haritayı bir bölmede açmak için üst çubukta
**Diğer → Araçlar → Harita** yolunu izleyip bölmede **3B**’yi seçin. Bazı sayfaların başlık çubuğundaki harita simgesi
haritayı pencerenin tamamında açar. Geri dönmek için **Pencereye dön** düğmesini kullanın veya Esc tuşuna basın.
Makineler binalarla, projeler katlarla gösterilir. Çalışan her ajanın bir masası vardır.
Sahneden veya rehberden bir bina, kat ya da ajan seçin. Tek katlı bina doğrudan o katta açılır. Konum çubuğunda bina görünür.
Çok katlı bina görünümü doldurur. Listede her katta sizi bekleyen, çalışan ve bu iki durumda olmayan ajanları, süren görevleri ve Ofis açıkken gerçekleşen son değişikliği görürsünüz.
Sizi bekleyen ajanların bulunduğu katlar önce gelir.
Başlığın altındaki **Simgeler ve tuşlar** bölümünde görseller ve durum renkleri açıklanır.

Aydınlatmayı sabitlemek için sahnenin altındaki **Zaman** menüsünde **Gündüz**, **Akşam** veya **Gece** seçeneğini kullanın.
Varsayılan **Yerel saat** seçeneği Ofis’i görüntüleyen cihazın saatini kullanır. Gündüz 06.00’da, akşam 17.00’de, gece 20.00’de başlar.
Akşam ve gece lambalar çalışma alanlarını ve yolları aydınlatır. Ekranlardan masalara soğuk tonlu bir ışık yansır.

Bina etiketi sizi bekleyen, çalışan ve bu iki durumda olmayan ajanların sayısını penceredeki durum simgeleriyle gösterir.
Etiket binayı kapatmadan üstünde, yer yoksa yanında görünür.
Kampüs ve bina görünümünün altındaki **Etiketler** ile içeriği seçin.
**Kısa** (varsayılan) adı, noktayı ve sayıları gösterir. **Tam** bunlara projeleri, son değişikliği ve çevrimdışı makinenin en son ne zaman görüldüğünü ekler.
**Yalnızca sizi bekleyenler** seçeneğinde sadece sizi bekleyen ajanların etiketleri kalır. Her kat masalar için kendi **Etiketler** seçimini saklar.
Çevrimdışı makinenin etiketinde **Çevrimdışı** ve son ajan sayısı görünür. Bina önünde büyük bir asma kilit vardır.
Pencereler ve ekranlar karanlık, kat ışıkları gri, masalar ve bahçeler boştur.

Kat etiketi projenin ajanlarını aynı biçimde sayar. Bir ajan sizi bekliyorsa açık cephe boyunca ve pencerelerin altında ışık şeritleri kehribar renginde yavaşça yanıp söner.
**Hareketi duraklat** veya sistemin hareketi azaltma ayarı açıkken kehribar rengi ışık sabit kalır. Çalışan ajanların olduğu katlar çalışma rengini alır.
Kampüste figürün üzerindeki geniş çizgi, ajanın çalıştığını gösterir. Hareketi duraklattığınızda da çizgi görünür.
Masada ajanın adının altındaki satır durumu ve yaptığı işi gösterir. Burada bir istek, üstlendiği pano görevi veya son sohbet mesajının ilk satırı görünebilir.
Bunlar yoksa o durumda ne kadar kaldığını görürsünüz. İşi olmayan ajanlar bahçede mola verir ve masa etiketinde bu belirtilir.
Kattaki pano duvarının etiketi proje panosunun adını ve **Bekleyen**, **Yapılıyor**, **İnceleme** ve **Bitti** sütunlarındaki görev sayılarını sütun renkleriyle gösterir.
Duvarda sütun başına en fazla dört kart görünür. Panoyu açmak için etikete tıklayın.
Makineleriniz arasındaki mesajlar **Agora'nız** üzerinden geçer. **GitHub** binasında projelerinizin pull request ve issue’ları bulunur.

Görünümü döndürmek için sürükleyin. Yakınlaştırmak için tekerleği veya iki parmağınızı kullanın. Kaydırmak için sağ tuşla sürükleyin.
Sahne odaktayken ok tuşlarıyla kaydırabilir, Shift, Ctrl veya ⌘ ile birlikte ok tuşlarını kullanarak döndürebilirsiniz.
+ ve − ya da Page Up ve Page Down ile yakınlaştırıp uzaklaştırın. Bu tuşlar **Simgeler ve tuşlar** bölümünde de listelenir.
Kampüsü ekran boyutunda gezmek için **Tam ekran** seçeneğini kullanın. Ajanın normal denetimlerine erişmek ve istekleri yanıtlamak için ajanı masasından açın.

Sahnenin yanındaki panelde **Kampüs**, **Rehber** ve **Mesajlar** bölümleri bulunur. Bir satırın tamamını okumak için işaretçiyi üzerine getirin.
Sahneye yer açmak için **Paneli gizle**, paneli geri getirmek için **Paneli göster** seçeneğini kullanın.
Seçiminiz bu cihazda saklanır. Henüz seçim yapmadıysanız panel dar ekranlarda gizli açılır.
Telefonda paneli açıp kapatmak için sahnenin altındaki makine sayısına dokunun.

**Kampüs** çevrimiçi bina sayısını, çevrimdışı bina varsa toplamı, çalışan, boşta olan ve sizi bekleyen ajanları, bekleyen, süren ve incelemedeki işleri gösterir.
Bina ve kat etiketleri sizi bekleyen, çalışan, boşta olan ve işini bitiren ajanları aynı biçimde sayar.
Ofis genelinde boşta olmak, devam eden görevi olmadan mola vermek anlamına gelir.
Görevi sürerken boşta kalan ajan **Kampüs** içinde **Durdu** altında listelenir. Masasında kolları aşağıda, başı eğik durur.
İşini bitiren ajan bir kez gerinir. Ekranında ve monitörünün arkasında yeşil bir onay işareti görünür.
Bir projeyi seçerek farklı makinelerdeki katlarını görün. Bir konumu seçerek kata gidin veya proje özetinden paylaşılan panoyu açın.
**Binalar arası trafik** listesi son iletilen mesajları yöne göre gruplar. Son mesajı basınçlı tüp ağında izlemek için satırı seçin.
Mesajları tek tek görmek için **Mesajlar** bölümünü kullanın.

**GitHub** binası seçili projenin GitHub takibini açar.
İlk başarılı okumadan sonraki kontrollerde görülen yeni veya güncellenmiş pull request ve issue’lar GitHub’dan depoyu izleyen makineye gider.
Önceki liste tam değilse ilk kez görülen bir öğe daha önce de var olmuş olabilir. Bu durumda Ofis yalnızca bildiği öğelerdeki doğrulanmış değişiklikleri duyurur.
GitHub binasında çevrimiçi bir çalışma alanı seçip yerel commit geçmişini okuyabilirsiniz. Yerel commit’in bulunması uzak depoya gönderildiğini kanıtlamaz.
**Görev listesine ekle** seçeneği varsa ilgili pull request veya issue için inceleme görevi açar.
Ofis kabul edilen görevi gösterir ve kampüsteki panoya teslimini izler. Atamaya devam etmek için **Proje görevlerini aç** seçeneğini kullanın.
**İşlem taslağı oluştur** seçeneği varsa proje sahibi binadan özel bir GitHub işlem taslağı kaydedebilir.
Taslak ayrı bir karar verilene kadar kuyrukta kalır. Bağlantı ayarları ve kontrol sıklığı için `agora manual github` komutuna bakın.

Pano projenin paylaşılan görevlerini gösterir. Yeni doğrudan mesajlar aynı binada kâğıt uçak olarak uçar.
Binalar arasında ise Hub üzerinden basınçlı tüplerde kapsüllerle taşınır. Yeni görev atamaları ve teslim edilen devirler kart olarak ilerler.
Görev teslim edilince alıcı panoya gider. Onay bekleyen ajanın işareti **Sizi bekliyor** ile aynı durumdan gelir.
Kedi binaları ve dağıtım binasının önündeki avluyu dolaşır, duraklarda çevresine bakar ve toplantı odasının yanındaki minderinde uyur.
Bir ajan yaklaşınca kalkar. Hareket yoksa sonraki durağında uyuklar. Bir ajan sizi bekliyorsa yanına gidip orada bekler.
Kampüste o binaya en yakın avlu kenarında bekler. Ardından gezintisine döner. İguana toplantı masasındaki yaşam alanında dinlenir.
Bir katta dokuz masa vardır. Daha fazla ajan olduğunda toplantı odası ortak çalışma alanına dönüşür.
Ek ajanların her biri kendi renklerinde küçük bir figür olarak görünür. Üstlerinde durumları yazar. En fazla 96 figür gösterilir.
Kattaki “+N” ad etiketi olmayan ajanların sayısıdır. Bir figürü seçtiğinizde ajan açılır ve bir masaya geçer.
Çevrimdışı makineler rehberde kalır. Kalabalık sahnelerde ilk görünümün dışındaki binaları, katları ve masaları rehberden ziyaret edin.

Kampüste dağıtım binasının çevresinde içleri görünen binalar, bitkilerle çevrili yollar ve bir yansıma havuzu vardır.
Varsayılan görünüm dar bölmelerde bile binaları ve araziyi mevcut alana sığdırır. Makine eklendikçe binalar birbirine yakın gruplar oluşturur.
Binaları çatı biçimlerinden ve malzemelerinden ayırt edebilirsiniz. Meşe döşemeyi, ayakta çalışma masalarını, kahve köşesini, donanım dolabını,
toplantı ve okuma alanlarındaki mobilyaları görmek için bir kata yaklaşın.
Ajan figürlerinin biçimleri araç ailesine göre değişir. Durum işaretleri ve adlar hangi ajanın çalıştığını veya sizi beklediğini gösterir.
Terminal, sohbet ve Shell ajanlarının masalarındaki monitörler ve donanım farklıdır.
Sahnede temsili ekranlar ve canlı durum göstergeleri vardır. Çıktıyı okumak için ajanı açın.
İki temayı `docs/ux/screens/office-workstations-dark.png` ve `docs/ux/screens/office-workstations-light.png` dosyalarında görebilirsiniz.

Figürünü yakından görmek için bir ajan seçin. Figürler katta mobilyaların çevresinde yürürken kol ve bacaklarını hareket ettirir,
birbirlerine yol verir, çalışırken klavyeye uzanır ve görev panosuna vardıklarında birer el kaldırır.
Kedi koridorda yol verir. Ajanlar aynı panoyu ve asansörü sırayla kullanır. Ajan binmeden önce platform kata yanaşır.
Bir ışık platformun hangi katta olduğunu gösterir. Yumuşak gölgeler figürleri ofis zemini ve bahçe terası boyunca izler.
Terasta yürürken figürlerin yüksekliğini aşağıda kalan ayak belirler.
Hareketi duraklattığınızda veya sistemin hareketi azaltma ayarını kullandığınızda figürler sabit kalır.
Çalışan bir figürü `docs/ux/screens/office-agent-work-dark.png`, bahçedeki bir figürü `docs/ux/screens/office-agent-contact-light.png` dosyasında görebilirsiniz.

Etkin bir görev üstlenmemiş boşta kalan ajanlar bahçe yollarına dağılır.
Daha çok masası olan binalarda meyve ağaçlarının, çiçek tarhının ve çeşmenin çevresinde ek avlular açılır. Oklar tek yönlü yolları gösterir.
Ajanlar önden yürüyene mesafe bırakır ve avluya girmeden önce yer açılmasını bekler.
Katın genel görünümünde adları masalarında kalır. Bahçedeki ajanı görmek için adını seçin.
Atama, teslim edilen bir devir veya çalışma durumuna geçiş ajanı katına geri getirir. Onayınızı bekleyen ajanlar kolay bulabileceğiniz yerde kalır.
Bahçede dinlenen ajanları bulmak için **Rehber** bölümünde **Durum → Molada** seçeneğini kullanın. Bahçeler terminal ajanları ve sohbet ajanları için aynı durum bilgisini kullanır.
Ajan hareket halindeyken bir iz dönüş yolunu gösterir.
**Kampüs** ve **Rehber** altındaki **İşe dönen ajanlar** bölümünde yoldaki ajanları ve dönüşü bir teslimat başlattıysa görev başlığını görebilirsiniz.
Rotasını izlemek için ajanı buradan veya sahneden seçin. Başka yere bakmak için sürükleyin. **Görünümü sıfırla** ile izlemeye devam edin.

Kampüste arama yapmak için **Rehber** bölümünü kullanın. İlk sonuca gitmek için Enter tuşuna basın.
Sizi bekleyen ajanları **Sizi bekliyor**, bahçede dinlenenleri **Molada** ile bulun.
Kattaki listede her ajanın adının altında masa etiketindeki gibi yaptığı iş görünür.
İncelemek için sahnedeki kata veya masaya tıklayın. Konum çubuğundan kata, binaya veya kampüse dönebilirsiniz.
**Tepeden görünüm** ile doğrudan yukarıdan bakabilirsiniz. Ajan masasında varsa çalışma alanı, dal, model ve geçerli atamalar gösterilir.
**Proje görevlerini aç** seçili katın paylaşılan panosunu açar.

Göz hizasında gezmek için bir kat seçip **İçeride yürü** seçeneğini kullanın.
WASD ile ilerleyin, ok tuşlarıyla yürüyüp dönün veya yön düğmelerini basılı tutun. Çevreye bakmak için sahneyi sürükleyin.
Yakındaki bir masaya veya görev panosuna doğrulup **E** veya **Enter** tuşuna basın ya da görünen etkileşim düğmesine tıklayın.
Genel görünüme dönmek için sahne odaktayken **Esc** tuşuna basın veya **Yürüyüşten çık** seçeneğini kullanın.
Yürüyüşü siz yönetirsiniz. Çevredeki hareketler duraklatıldığında da yürüyebilirsiniz.

**Mesajlar** son mesajları hedefleriyle gösterir. Aynı makinede kalan bir mesajın başlığında **laptop içinde**, makineler arasında giden bir mesajda **laptop → Studio** gibi bir ifade görürsünüz.
**Mesajlar** düğmesindeki sayı, bölümü son açtığınızdan beri gelen mesajların ve yeni değişikliklerin toplamıdır.
Geçerli konuma göre süzebilir, göndereni veya alıcıyı ziyaret edebilir ya da doğrudan mesajın yolunu sahnede izlemek için **Rotayı göster** seçeneğini kullanabilirsiniz.
Rotayı görüntülemek yeni bir mesaj göndermez. Önceki konuma dönmek için **Rotayı kapat** seçeneğini kullanın.

Hareketi duraklatabilirsiniz. Sisteminizin hareketi azaltma tercihi de uygulanır.
WebGL 2 kullanılamadığında rehber, panolar ve son mesajlar çalışmaya devam eder.

## Dosya okunurken uygulanan kurallar

- Geçerli JSON olmayan dosyalar reddedilir. `version` bir tam sayı olmalı ve 1’i aşmamalıdır. Daha büyük bir sayı daha yeni sürümle oluşturulan dosyayı belirtir.
  `root` bulunmalı ve `type` değeri tanınmalıdır. Geçersiz bölünme yönü, `panel` alanı eksik bölme veya sekme grubunda bölünme de ret nedenidir.
- En fazla 32 bölme ve kökten bölmeye kadar bölme dahil en fazla altı düzey olabilir.
- Bazı değerler uyarı verilmeden düzeltilir. Oranlar eksik, sayıca yanlış veya sıfır ya da negatifse alan eşit paylaşılır.
  Oranların toplamı 1 olacak şekilde ölçeklenir. Boş bölünme veya sekme grubu kaldırılır. Tek alt öğeli bölünmenin yerini o öğe alır.
  Aynı yöndeki iç içe bölünmeler birleştirilir. `active` geçerli aralıkta tutulur. Boyut değiştirirken hiçbir alt öğenin payı %10’un altına düşmez.
- Terminal istemcisi en fazla 256 KiB dosya okur. Daha büyük dosyalar okunmadan reddedilir.

## Örnek

İki ajan yan yana, yanıtınızı bekleyen istekler altlarında görünür.

```json agora-layout
{
  "version": 1,
  "root": {
    "type": "split",
    "direction": "column",
    "ratios": [0.7, 0.3],
    "children": [
      {
        "type": "split",
        "direction": "row",
        "ratios": [0.5, 0.5],
        "children": [
          { "type": "pane", "id": "p1", "panel": "agent", "bind": { "agent": "laptop/agent-1" } },
          { "type": "pane", "id": "p2", "panel": "agent", "bind": { "follow": "attention" } }
        ]
      },
      { "type": "pane", "id": "p3", "panel": "approvals" }
    ]
  }
}
```
