# Klavye kısayolları dosyası yazma

Web penceresindeki ve terminal istemcisindeki her eylem, sabit bir kimliği olan bir **komuttur**.
Bir **klavye kısayolları dosyası** ile komutlara istediğiniz tuşları atayabilirsiniz. Yalnızca değişikliklerinizi yazın.
Dosyada adı geçmeyen komutlar varsayılan tuşlarını korur. Her iki istemci aynı dosyayı aynı kurallarla okur ve aynı dosyaları geçerli sayar.

## Dosyanın konumu

- **Web penceresi** dosyayı tarayıcıda tutar. **Ayarlar > Klavye** bölümünü açın veya komut paletinde (Ctrl K) **Klavye ayarları** komutunu seçin.
  **İçe aktar…** seçeneğiyle dosyanın içeriğini yapıştırın veya dosyayı seçin. **Dışa aktar** ile `keybindings.json` dosyasını indirebilirsiniz.
  Sorun varsa dosyanın tamamı reddedilir, sorunlar listelenir ve hiçbir şey değişmez.
- **Terminal istemcisi** için dosyayı Agora klasörüne (`$AGORA_HOME`, tanımlı değilse `~/.agora`) `keybindings.json` adıyla kaydedin.
  `agora tui` dosyayı açılışta okur. Sonraki değişiklikler bir sonraki açılışta uygulanır. Sorun varsa varsayılan tuşlar kullanılır ve alt satırda nedeni gösterilir.
  Alt satır, komutlar ve ipuçları yürürlükteki tuşları gösterir. Tuşu olmayan komutun yanında tuş yazmaz.

İstemci desteklemediği komutu dosyada tutar ve ona tuş atamaz. Böylece iki istemci için tek dosya kullanabilirsiniz.

## Dosya biçimi, sürüm 1

```json
{
  "version": 1,
  "bindings": [
    { "command": "palette.open", "keys": ["ctrl+p", "meta+p"] },
    { "command": "layout.preset-2x2", "keys": ["ctrl+k 2"] },
    { "command": "attention.next", "keys": [] }
  ]
}
```

- `version` değeri `1` olmalıdır. Daha büyük bir sayı dosyanın daha yeni bir sürümle oluşturulduğunu gösterir ve dosya reddedilir.
- `bindings` içinde en fazla 200 `{ "command", "keys" }` kaydı olabilir. Üst düzeyde veya kayıtlarda başka alan kullanamazsınız.
- Her kayıt komutun önceki tuşlarının **yerini alır**. `[]` tümünü kaldırır. Her komutu bir kez yazabilir ve en fazla dört kısayol atayabilirsiniz.
- Dosya en fazla 64 KiB olabilir.

## Tuşlar

Bir kısayol tek bir tuş birleşiminden veya aralarına bir boşluk koyduğunuz iki ardışık birleşimden (`ctrl+k 2`) oluşur.

```
Stroke   = Modifier "+" ... Key
Modifier = ctrl | alt | shift | meta              (ayrıca control, option, opt, cmd, command, super, win)
Key      = a ... z | 0 ... 9 | - = [ ] \ ; ' , . / `
         | f1 ... f12 | enter | escape | tab | space | backspace | delete | insert
         | home | end | pageup | pagedown | up | down | left | right
```

- Büyük ve küçük harf ayrımı yapılmaz. Değiştirici tuşların sırası önemsizdir ama tümü tam olarak eşleşmelidir.
  Örneğin Ctrl+Alt+K, `ctrl+k` komutunu çalıştırmaz.
- `meta` Mac’te ⌘, diğer sistemlerde Windows veya Super tuşudur. Mac’te ⌘, diğer sistemlerde Ctrl kullanmak için ikisini de yazın (`ctrl+p`, `meta+p`).
- İkinci birleşim için 1,5 saniye beklenir. Esc ile iptal edebilirsiniz.
- Web penceresi harfleri ve rakamları klavyedeki yerlerine göre eşleştirir. Klavye düzeni ve Shift bunu değiştirmez.
  Odak bir terminaldeyken ⌘ ile basılan tuşlar ve Ctrl+Shift ile basılan harfler dışında tüm tuşlar terminaldeki programa gider.
- Terminal istemcisine tuşların ürettiği karakterler ulaşır. Shift ile basılan harf büyük gelir (`shift+n` için N).
  Shift ile basılan rakam veya işaret, Ctrl+Shift birleşimleri ve `meta` istemciye ulaşmadığı için bu kısayollar çalışmaz.
  Ajan sekmesindeki tüm tuşlar ajana gider. Yalnızca her yerde çalışan komutların Alt içeren tek adımlı kısayolları bundan muaftır.

## Dosyadaki kısıtlamalar

- İstekleri yanıtlayan bir komuta tuş atayamazsınız. `request.*`, `approval.*`, `approve`, `allow` veya `deny` adlı bir komut dosyanın reddedilmesine yol açar.
- `window.safe-mode` kısayolunu değiştiremezsiniz. Güvenli kip tuşları Ctrl+Alt+Shift+S ve ⌘⌥⇧S olarak sabittir.
- Kısayolun hiçbir adımında sabit tuşları kullanamazsınız. Bunlara Tab, Shift+Tab, Esc, Enter, Boşluk ve ok tuşları dahildir.
  Terminalde kopyalama, bulma ve yapıştırma tuşları (Ctrl+Shift+C, Ctrl+Insert, Ctrl+Shift+F, Ctrl+Shift+V, Shift+Insert, ⌘C, ⌘F, ⌘V),
  düzenleme tuşları (Ctrl veya ⌘ ile A, X, Z ve ayrıca Ctrl+C, Ctrl+V, Ctrl+Y, Ctrl+Shift+Z, ⌘⇧Z) ve güvenli kip tuşları da sabittir.
- Terminal istemcisinin ayırdığı tuşları devralamazsınız. İstekleri `y`, `n`, `shift+a`, `alt+y`, `alt+n`, `alt+a`, `alt+shift+y`, `alt+shift+n` ve `alt+shift+a` ile yanıtlarsınız.
  `ctrl+]`, `f12`, `j`, `k`, `home` ve `end` gezinme içindir. Web penceresinde başka işlevleri olabildiğinden bu tuşları dosyaya yazabilirsiniz.
  Terminal istemcisi bunları atamanın dışında bırakır ve size bildirir.

İki komutun tuşları aynıysa veya biri diğerinin ilk adımıysa dosya kabul edilir. Çakışma **Ayarlar > Klavye** bölümünde gösterilir.

## Web penceresindeki komutlar

| Web penceresi komutu | Varsayılan tuşlar |
| --- | --- |
| `palette.open` | Ctrl+K, ⌘K, Ctrl+Shift+K |
| `attention.next` (sizi bekleyen sıradaki ajan) | N |
| `window.agents` (ajan listesini gösterir veya gizler) | Ctrl+B, ⌘B, Ctrl+Shift+B |
| `pane.tab-1` … `pane.tab-9` | Alt+1 … Alt+9 |
| `side.place-1` … `side.place-6` (sağ kenar çubuğu: 1 Sizi bekleyenler, 2 Değişiklikler, 3 Projeler, 4 Ekip sohbeti, 5 Kopyalar, 6 varsa Kullanım) | Alt+Shift+1 … Alt+Shift+6 |
| `window.safe-mode` (sabit) | Ctrl+Alt+Shift+S, ⌘⌥⇧S |
| `window.zoom-in`, `window.zoom-out`, `window.zoom-reset` (yalnızca masaüstü uygulamasında tüm sayfanın boyutu) | Ctrl+=, ⌘=; Ctrl+-, ⌘-; Ctrl+0, ⌘0 |
| `go.home`, `go.machines`, `go.settings`, `go.keyboard`, `go.audit` | yok |
| `agent.start`, `terminal.new` | yok |
| `clipboard.open` (paylaşılan panonuzu açar) | yok |
| `helper.start` (varsayılan hazır ajan Yardımcı’yı başlatır) | yok |
| `project.start-here` (sol listede proje satırı odaktayken + düğmesi gibi projenin olağan ajanını başlatır) | A |
| `tool.terminal`, `tool.changes`, `tool.files`, `tool.manager` | yok |
| `panel.fleet`, `panel.approvals`, `panel.tasks`, `panel.messages`, `panel.usage`, `panel.preview`, `panel.map`, `panel.theme` (telefonda `panel.tasks`, `panel.messages` ve `panel.usage` Projeler, Ekip sohbeti ve Kullanım ekranlarını açar) | yok |
| `machines.allow`, `window.lock`, `link.reconnect` | yok |
| `language.system`, `language.en`, `language.tr` | yok |
| `theme.editor`, `plugins.open`, `gallery.open` | yok |
| `help.manual` (bu sürümün kılavuzunu açar) | yok |
| `chat.everyone` (tüm ajanlara mesaj gönderir) | yok |
| `cards.editor` (ajan kartı tasarımlarını açar) | yok |
| `sounds.toggle`, `agent.mute-sounds` | yok |
| `layout.preset-1x1`, `layout.preset-2x1`, `layout.preset-1x2`, `layout.preset-2x2`, `layout.preset-3x2`, `layout.preset-focus` | yok |
| `layout.close-pane` (odaktaki bölmeyi veya sekmeyi kapatır, ajan çalışmaya devam eder) | Ctrl+W; ⌘W (macOS masaüstü uygulamasında) |
| `layout.reopen` (son kapatılan sekmeyi yeniden açar) | Ctrl+Shift+T; ⇧⌘T (macOS masaüstü uygulamasında) |
| `notice.focus` (bildirim varken odağı bildirime taşır: Agora güncellendiğinde Yeniden yükle düğmesine, yeni bir sürüm çıktığında Aç düğmesine geçer) | yok |
| `typing.focus-bar` (terminalden yazma izni çubuğuna geçer, Tab çubukta kalır, Esc geri döner) | Ctrl+Shift+X, ⇧⌘X |
| `tabs.close-others`, `tabs.close-after`, `tabs.close-group`, `layout.close-all` (yalnızca görünümleri kapatır) | yok |
| `layout.maximize`, `layout.split-right`, `layout.split-down`, `layout.move-out`, `layout.reset`, `agent.copy-name` | yok |

Tarayıcınız Ctrl+W ve Ctrl+Shift+T tuşlarını kendi sekmeleri için kullanabilir; o zaman Ctrl+W tarayıcı sekmesinin tamamını kapatır.
Böyle bir tarayıcıda görünümü, sekmesine sağ tıklayınca açılan menüden kapatın veya yeniden açın. Odak terminaldeyken Ctrl+W orada çalışan programa gider.

Geçerli kısayolları görmek için **Ayarlar → Klavye** bölümünü açın. Kimliğini görmek istediğiniz komutun adının üzerine gelin.
Kimliklerin hep görünmesi için **Ayarlar → Gelişmiş → Komut adlarını göster** seçeneğini açıp **Klavye** bölümüne dönün.

## Terminal istemcisindeki komutlar

| Terminal istemcisi komutu | Varsayılan tuşlar |
| --- | --- |
| `palette.open` | Ctrl+K, Alt+K, Alt+Shift+K |
| `attention.next` | Shift+N |
| `pane.tab-1` … `pane.tab-9` | Alt+1 … Alt+9 |
| `layout.preset-1x1`, `layout.preset-2x1`, `layout.preset-1x2`, `layout.preset-2x2`, `layout.preset-focus`, `layout.preset-3x2` | 1, 2, 3, 4, 5, 6 |
| `layout.maximize`, `layout.pane-previous`, `layout.pane-next` | z, h, l |
| `layout.split-right`, `layout.split-down`, `layout.close-pane`, `layout.swap-next`, `layout.move-next`, `layout.take-out` | yok |
| `layout.wider`, `layout.narrower`, `layout.taller`, `layout.shorter`, `layout.save-as`, `layout.reset` | yok |
| `window.mouse`, `window.details` | m, Alt+M, Alt+Shift+M; i |
| `tab.close`, `app.quit`, `machines.clean-up`, `machines.rename`, `machines.workspaces`, `agent.remove-workspace` | w; q; yok; yok; yok; yok |
| `agent.start`, `agent.start-in-folder`, `agent.stop`, `agent.resume`, `agent.start-again`, `agent.review`, `agent.files` | s, f, x, u, Shift+U, r, o |
| `board.open`, `agent.helpers`, `agent.remove`, `device.ask`, `devices.approve`, `typing.grant`, `machines.pair`, `theme.choose` | b, e, d, a, v, g, p, t |
| `agent.last-reply` | Shift+R |
| `open-url.open` | Shift+O |
| `panes.read-files` | Shift+F |

## Örnek

Bu örnekte 2 × 2 yerleşimi için Ctrl+G ardından 4, odaktaki bölmeyi büyütmek için Ctrl+G ardından Z tuşlarına basın.
Sizi bekleyen sıradaki ajana geçişin kısayolu kaldırılır. Örnek iki istemcide de çalışır.

```json agora-keys
{
  "version": 1,
  "bindings": [
    { "command": "layout.preset-2x2", "keys": ["ctrl+g 4"] },
    { "command": "layout.maximize", "keys": ["ctrl+g z"] },
    { "command": "attention.next", "keys": [] }
  ]
}
```
