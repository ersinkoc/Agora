# Tema dosyası yazma

**Tema**, renkleri, boyutları ve önceden belirlenmiş birkaç seçeneği içeren küçük bir JSON dosyasıdır. Kod, CSS, `url()` veya ağdan alınan içerik barındıramaz.
Web penceresi ve terminal istemcisi aynı dosyayı aynı kurallarla okur. Birinin kabul ettiği dosyayı diğeri de kabul eder.
Yeni dosyalar için aşağıdaki 2. biçimi kullanın. 1. biçimdeki dosyalar da okunur.

**Ayarlar → Görünüm** bölümünde **Köşeler** ile köşe biçimini, **Boşluk** ile satırlar ve kartlar arasındaki boşluğu ayarlayın. Temayı değiştirdiğinizde köşe biçimi seçiminiz korunur.

**Ajanlar** bölümünde **Görünüm** menüsünden **Satır**, **Kart**, **Ayrıntılı**, **Kutular** veya **Tablo** seçin.
**Satır** veya **Kart** görünümünde **Çalışan ajanları ayrıntılı göster** seçeneğini açarak çalışan ajanlar hakkında daha fazla bilgi görebilirsiniz.
**Tablo** görünümünde sıralamak istediğiniz sütunun başlığını seçin. Sıralamayı tersine çevirmek için aynı başlığı tekrar seçin.

Ajanlar listesi için **Ayarlar → Görünüm** bölümünde **Ajan kartı tasarımları** altındaki **Tasarım seç** düğmesine basın veya komut paletinde **Ajan kartı tasarımları** ifadesini arayın.
**Git dalı** veya **Oturum başlığı** gibi bir alana göre arama yapabilir, satır sayısına göre süzebilir ve sık kullandığınız tasarımları en üste sabitleyebilirsiniz.
**Karşılaştır** ile iki tasarımı aynı örnek ajanla veya çalışan bir ajanla görebilirsiniz. Bir genişlik seçip hangi alanların yalnızca bir tasarımda yer aldığına bakın.
Kapanan ajanların çıkış kodunu ve çalışma süresini görmek için **Çalışma özeti** tasarımını seçin. **Makine kaynakları** yerel hizmetin makinedeki toplam bellek kullanımını gösterir.
**Geciken değişiklikler** dosyaların ve commit’lerin ne kadar süredir beklediğini gösterir.
Tasarımı bu cihazda kullanmak için **Uygula** düğmesine basın. Tasarımları düzenlediyseniz **Kaydet ve uygula** veya **Değişiklikleri kaydet (N) ve uygula** seçeneğini kullanın.
Belirli bir ajan, proje veya makine için ajanın satırında **⋯ → Kart tasarımı seç** yolunu izleyin.

## Pencerede terminal renkleri

**Ayarlar → Terminal → Terminal renkleri** bölümünde **Pencereyle aynı**, **Her zaman koyu** veya **Her zaman açık** seçin.
Bu ayar terminal renklerini pencerenin geri kalanından bağımsız değiştirir. Renk düzeni güncellemesi isteyen programlara
değişiklik bildirilir; ancak çalışan program başlarken seçtiği renklerde kalabilir. Seçim bu cihazda saklanır.

## Dosyanın konumu

- **Terminal istemcisi** için dosyayı Agora klasörüne (`$AGORA_HOME`, tanımlı değilse `~/.agora`) `themes/NAME.json` olarak kaydedin.
  Doğrudan `themes` klasöründe bulunan `*.json` dosyaları ada göre listelenir (en fazla 200).
  `agora tui` içinde ajan listesindeyken `t` tuşuna basın veya komutlardan **Tema…** seçeneğini açın. Bir dosya kullanılamıyorsa en fazla 50 neden gösterilir, kalanların sayısı belirtilir.
  Seçiminiz `tui-theme` dosyasında tek satırda tutulur. Değer `terminal`, `built-in ID`, `file dark NAME.json` veya `file light NAME.json` olabilir.
  Kullanılan dosya değiştiğinde yeniden okunur.
- **Web penceresinde** komut paletinden (Ctrl K) **Temayı düzenle** komutunu açıp **İçe aktar…** seçeneğini kullanın.
  Pencere temaları tarayıcıda saklar. **Ayarlar → Görünüm** bölümünde **Daha fazla** seçeneğini açın.
  **Temalarım tüm cihazlarımda aynı olsun** varsayılan olarak açıktır. Bu seçenek temalarınızı, paketlerinizi, seçili temayı ve
  makinelere ve projelere verdiğiniz çerçeve renklerini cihazlarınız arasında eşitler. Klasördeki tema dosyaları eşitlenmez.
  Çerçeve renkleri tema dosyasına yazılmaz.

## Yazı boyutu

Yazı boyutunu birbirinden bağımsız üç ayar değiştirir:

- **Tarayıcınızın yazı boyutu**, tarayıcının kendi ayarlarındadır. Terminaller dışında bütün pencere ona uyar. Sayfayı yakınlaştırmak ise
  farklıdır: terminaller dahil her şeyi büyütür. Masaüstü uygulamasında bunun kısayolları vardır
  (`keys` sayfasına bakın).
- **Agora'nın yazı boyutu** temaya aittir. **Büyük yazı** temasını seçin veya komut paletinden (Ctrl K) **Temayı düzenle** komutunu açıp
  **Yazı boyutu** değerini değiştirin. Tarayıcının boyutuyla birlikte etki eder: ikisini de büyütürseniz iki artış birlikte uygulanır.
- **Terminallerin yazı boyutu.** Terminal bölmesinin **⋯** menüsünde **Terminal** başlığı altındaki **Daha küçük yazı** veya
  **Daha büyük yazı** seçeneğini kullanın. Seçiminiz bu tarayıcıda veya masaüstü uygulamasında
  saklanır ve oradaki bütün terminaller için geçerlidir. Tarayıcının yazı boyutu ve tema onu değiştirmez.

## Biçim 2

```json
{
  "agora-theme": 2,
  "name": "Harbour",
  "inherits": "slate",
  "dark": {
    "tokens": { "accent": "#5cc8c2" },
    "regions": { "sidebar": { "surface": "#0b1016" } },
    "terminal": { "background": "#0b1016", "foreground": "#d8e1ea" },
    "syntax": { "keyword": "#ff9e8f" }
  },
  "light": { "tokens": { "accent": "#0b6e69", "on-accent": "#ffffff" } },
  "shape": { "radius-m": "10px" },
  "text": { "font-mono": "'JetBrains Mono', monospace", "weight": 400, "line-height": "normal", "ligatures": true },
  "chrome": { "pane-borders": "always", "pane-gap": 8, "tab-style": "pill", "density": "compact" }
}
```

Hiçbir düzeyde başka alan kabul edilmez. `agora-theme`, `name` ve en az bir görünüm (`dark`, `light` veya `inherits`) zorunludur. Diğer değerler isteğe bağlıdır.

- `agora-theme` değeri `2` olmalıdır. Daha büyük bir sayı dosyanın daha yeni bir sürümle oluşturulduğunu gösterir ve dosya reddedilir.
- `name` 1–60 karakter olmalıdır.
- `inherits` başlangıç olarak kullanılacak yerleşik temayı seçer. `dark`, `light`, `high-contrast`, `large-text`, `slate` veya `sand` kullanabilirsiniz.
  Eksik değerler bu temadan, tema seçmediyseniz varsayılan koyu veya açık temadan alınır.
- `dark` ve `light` ilgili görünümün renklerini belirler. İkisini de tanımlayabilirsiniz. Her birinde şu alanlar bulunabilir.
  - `tokens` arka planı (`surface-0`), panelleri (`surface-1`), yükseltilmiş yüzeyleri (`surface-2`), `border`, `text`, `text-muted`,
    `accent`, `on-accent` ve ajan durumlarını (`state-working`, `state-needs-you`, `state-finished`, `state-idle`, `state-unknown`) kapsar.
  - `regions` ile pencerenin bölümlerine ayrı ayrı `surface`, `text` ve `line` renkleri verebilirsiniz. Bölüm adları
    `sidebar`, `tab-bar`, `pane-bar`, `status-line`, `cards`, `inputs`, `buttons`, `agent-entries`, `person-entries`, `code-blocks` olabilir.
  - `terminal` içinde `background`, `foreground`, `cursor`, `selection` ve 16 renk bulunur. Renklerin adları
    `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `white`, `bright-black`, `bright-red`, `bright-green`,
    `bright-yellow`, `bright-blue`, `bright-magenta`, `bright-cyan`, `bright-white` olarak belirlenmiştir.
  - `syntax` kod renklerini belirler. Alanları `keyword`, `string`, `comment`, `number`, `function`, `type`, `attr` ve `meta` olarak adlandırılır.
- `shape` temel yazı boyutunu (`text-16`, 16–24 px), boşluk birimini (`space-1`, 3–6 px) ve köşe yarıçaplarını belirler.
  `radius-xs` 0–16 px, `radius-s` 0–24 px, `radius-m` 0–32 px, `radius-l` 0–40 px olabilir. Boyutu `"18px"` veya `18` olarak yazabilirsiniz.
  Düğme, kart ve iletişim kutularının iki yanında aynı köşe boyutu kullanılır. Sohbet balonunun son köşesi daha küçüktür.
- `text` içinde `font-ui` ve `font-mono` için yüklü yazı tiplerinin adlarını virgülle ayırın. En fazla 200 karakter kullanın.
  Harf, rakam, boşluk ve `_ . , ' " -` kabul edilir. `weight` için 300, 400 veya 500, `line-height` için `"normal"` veya 1.2 ile 1.8 arasında bir sayı,
  `ligatures` için `true` veya `false` kullanın.
- `chrome` aşağıda açıklanan pencere çerçevesini belirler.

**Renk** değerini `#rgb` veya `#rrggbb` biçiminde yazın. Renk adları, `rgb()` ve saydamlık kabul edilmez.
Diğer yazı boyutları ve boşluklar (`text-12`, `space-2` vb.) `text-16` ve `space-1` değerlerinden hesaplanır. Bunları ayrıca yazamazsınız.
`ground`, `inset`, `side`, `brand-from`, `brand-to` ve `on-brand` de yüzeylerden ve vurgu renginden hesaplanır; bunları da yazamazsınız.

## Pencere çerçevesi

| Anahtar | Değerler | İşlevi |
| --- | --- | --- |
| `pane-borders` | `auto` (varsayılan), `always`, `off` | Bölmelerin arasındaki ve çevresindeki çizgiler |
| `pane-gap` | 0–16 px (varsayılan 0) | Bölmeler arasındaki boşluk |
| `line-width` | 0–2 px (varsayılan 1) | Penceredeki çizgilerin kalınlığı |
| `tab-bar` | `top` (varsayılan), `bottom` | Bölme çubuğunun yeri |
| `tab-style` | `underline` (varsayılan), `filled`, `pill` | Öndeki sekmenin görünümü |
| `density` | `normal` (varsayılan), `compact`, `roomy` | Çubuk, satır ve kartların yüksekliği |
| `state-display` | `symbol` (varsayılan), `dot`, `word` | Ajan durumunun liste ve sekmelerde gösterimi |
| `icons` | `lines` (varsayılan), `rounded` | Simge takımı |
| `shadow` | `soft` (varsayılan), `none`, `strong` | Kartların, ayar gruplarının, menü ve katmanların gölgeleri (`none` veya `layout: flat`: kartlar düz) |
| `motion` | `system` (varsayılan), `reduced`, `off` | Animasyon |
| `layout` | `canvas` (varsayılan), `flat` | İşin yükseltilmiş bir tuvalde ya da tek düz yüzeyde durması (Yüksek karşıtlık her zaman düzdür) |
| `glow` | `soft` (varsayılan), `none` | Tuvalin üstündeki yumuşak ışıltı |

Bir dosya `layout` ve `glow` ayarlarını yalnızca varsayılan değerlerinde değilse yazar: 0.3.90'dan eski bir pencere ya da terminal
istemcisi bunları içeren bir temayı kabul etmez.

Terminal istemcisi `pane-borders`, `pane-gap`, `line-width` ve `density` ayarlarını, `sidebar`, `tab-bar` ve `status-line` bölümlerini ve terminal renklerini uygular.
Diğer tema ayarlarını “Terminal istemcisinde kullanılmayanlar” altında listeler.

## Temanın değiştiremeyeceği öğeler

Şu durumlardan biri bile dosyanın tamamının reddedilmesine yol açar.

- Dosyada dikkatinizi gerektiren öğelere ayrılmış adlardan biri geçer (`danger`, `on-danger`, `diff-removed`, `approval-card`, `approval`, `focus-ring`, `focus`, `needs-you`, `attention`, `plugin-marker`).
- Ad dahil herhangi bir değer `url(`, `@import`, `;`, `}`, `expression(` veya `<` içerir.
- Dosya 256 KiB sınırını aşar. En fazla 50 sorun listelenir, kalanların sayısı gösterilir.
- Yazı yeterince okunaklı değildir. Her yüzeyde `text`, `text-muted` ve `accent` için en az 4,5:1, her durum rengi için 3:1 karşıtlık gerekir.
  `on-accent` ile `accent` arasında 4,5:1 gerekir. Rengi belirlenen her bölümün yazısı kendi yüzeyinde 4,5:1 sağlamalıdır.
  Yüzeyi ayrıca tanımlanan bölümlerde `text-muted` ve `accent` için de 4,5:1, her durum için 3:1 gerekir.
  Tema terminalde `foreground` veya `background` değerlerinden birini belirliyorsa bu ikisi arasında 4,5:1 gerekir.

Bazı durumlarda tema uygulanır ve yalnızca uyarı gösterilir. Bunlar 16 terminal renginin her biriyle terminal arka planı arasındaki 3:1 karşıtlık,
seçim renkleri ve web penceresindeki yumuşak tonlu arka planlarda kullanılan renklerle ilgili uyarılardır.

## Örnek

Bu küçük örnekte Arduvaz temasının vurgu rengi değişir ve sekmeler yuvarlatılır.

```json agora-theme
{
  "agora-theme": 2,
  "name": "Slate teal",
  "inherits": "slate",
  "dark": { "tokens": { "accent": "#5cc8c2" } },
  "chrome": { "pane-borders": "always", "tab-style": "pill" }
}
```
