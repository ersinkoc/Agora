# Ajanlarınıza birlikte çalışmayı öğretme

Agora, bir projedeki kodlama ajanlarına birlikte çalışmayı öğreten `agora-mesh` becerisiyle gelir. Ajanlar bu sayede projede kimlerin bulunduğunu görür, düzenlemeden önce dosya ayırır, panodan görev alıp rapor verir, iş devreder, mesaj gönderir ve karar size aitse durup sizi bekler. [`docs/skills/agora-mesh/SKILL.md`](../skills/agora-mesh/SKILL.md) dosyasındaki metin, içinde belirtilen sürümle karşılaştırılarak denetlenmiştir.

Beceriyi pencereden bir kez paylaşırsınız. Beceri yükleyebilen her ajan onu başlatıldığında alır. Bunun için Agora’nın sahibi olmanız ve cihazlarınız arasında kayıtlı bir tarayıcı kullanmanız gerekir. [Ajan başlatma](add-an-agent.md) rehberinin 2. adımına bakın.

## 1. Beceriyi paylaşın

Pencerenin sol çubuğunun altındaki **Ayarlar** bölümünden **Ajanlarla paylaşılanlar** sayfasını açın. Rehber henüz paylaşılmadıysa kartta **Agora rehberini paylaş** düğmesi görünür. Tek tıklamayla bu sürümle gelen metni imzalar ve tüm projelerle paylaşırsınız. Aynı düğme projenin **Ekip** sekmesinde de bulunur. Burada projedeki ajanların rehberi alıp almadığını görebilirsiniz.

Beceri listede `agora-mesh` adıyla görünür. Ajanlar beceriyi **bir sonraki başlatmada** alır. Çalışmakta olan ajanlar hemen almaz. Beceri adının altında hangi makinenin paylaşımı neden reddettiği belirtilir. “Hiçbir makine reddetmedi” ifadesi tüm makinelerin kabul ettiği anlamına gelir.

Agora’yı güncellediğinizde kartta paylaşılan rehberin güncel sürümle farklı olduğu belirtilir. **Agora rehberini güncelle** düğmesi yeni metni aynı projelerle paylaşır. Paylaşımı durdurmak için beceriyi kaldırın. Çalışan ajanlar durana kadar mevcut beceriyi kullanmaya devam eder.

## 2. Elle paylaşma seçeneği

Başka bir sürümün metnini veya yalnızca bir projeyle paylaşmak istediğiniz beceriyi eklemek için **Ajanlarla paylaşılanlar** bölümünde **Ekle** seçeneğini kullanın. Çalıştırdığınız sürümün [`docs/skills/agora-mesh/SKILL.md`](../skills/agora-mesh/SKILL.md) dosyasından aşağıdaki bilgileri kopyalayın.

1. **Ad** alanına `agora-mesh` yazın.
2. **Tür** olarak **Beceri** seçin.
3. **Ne zaman kullanılır** alanına başlıktaki açıklamayı (iki `---` satırı arasında) tırnak işaretleri olmadan yapıştırın.
4. **Talimatlar** alanına başlığın altındaki metnin tamamını kopyalayın.
5. **Kapsam** için beceriyi alacak ajanların projesini veya **Her proje** seçeneğini belirleyin.
6. **İmzala ve paylaş** düğmesine basın.

## 3. Hangi ajanlar beceriyi alır?

| Ajan | Başlatıldığında beceriyi alır mı? |
| --- | --- |
| Claude Code | Evet. Düğüm bir eklenti klasörü sunar. |
| Codex | Evet. Düğüm beceriyi Codex’in kendi eklenti önbelleğine eklenti olarak koyar. |
| OpenCode (sohbet) | Evet. Düğüm beceriyi ajanın yapılandırma klasöründe sunar. |
| WrongStack (terminal ve sohbet) | Evet. Düğüm terminalde `--skills-dir`, sohbette `WRONGSTACK_SKILLS_DIRS` kullanır. |
| Antigravity (terminal ve sohbet) | Henüz desteklenmiyor. |

Paylaşılan becerileri yüklemeyen türlerde aynı talimatları ajanın proje klasöründe okuduğu talimat dosyasına kendiniz ekleyin. Agora bu dosyaya sizin adınıza yazmaz. Metnin çalıştırdığınız sürümle eşleşmesine dikkat edin. Agora’yı güncellediğinizde metni de güncelleyin.

## 4. Becerinin ajana ulaştığını denetleyin

Projede beceri yükleyebilen bir ajan başlatın. Terminalinde veya sohbetinde hangi Agora becerisine sahip olduğunu ve ilk hangi çağrıyı yaptığını sorun.

```
Which Agora skill do you have, and what do you call first when you start?
```

Ajan `agora-mesh` becerisini ve ilk olarak `workspace_status` çağrısını belirtmelidir. Agora araçlarını listelemesini de isteyebilirsiniz.

## 5. Yapay zekâ ajanı kullanmadan Mesh’i elle deneyin

Gerçek bir ajanı kullanmadan önce mesajlar ve görevlerin nasıl çalıştığını görmek için aynı klasörde iki **Shell** ajanı başlatın (**Ajan başlat**, ya da `agora agent start shell --cwd FOLDER` komutunu iki kez çalıştırın) ve `agora agent list` ile onların kimliklerini okuyun, örneğin `agent-1` ve `agent-2`.

Mesh yalnızca ajanın kendi süreçleriyle iletişim kurar. Bu nedenle çağrıyı **ilk ajanın terminalinde** çalıştırın. `agent-1` terminalinden `agent-2` adlı ajana bir mesaj gönderin. Örnek kimliklerin yerine listede gördüğünüz gerçek kimlikleri kullanın.

**Linux veya macOS**

```sh
( printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"try","version":"0"}}}' '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"send_message","arguments":{"to":"agent-2","body":"hello"}}}'; sleep 3 ) | agora mesh stdio --socket ~/.agora/m/agent-1.sock
```

**Windows PowerShell**

İlk ajanın PowerShell oturumunda [ayar klasörünü bulma yönergeleriyle](install.md#find-your-settings-in-powershell) `$agoraHome` değişkenini ayarlayın. Yerel hizmetle aynı ana klasörü kullanın. Köprü, Windows’ta soket yolunu adlandırılmış kanala dönüştürür.

```powershell
$socket = Join-Path $agoraHome 'm\agent-1.sock'
& {
    '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"try","version":"0"}}}'
    '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"send_message","arguments":{"to":"agent-2","body":"hello"}}}'
    Start-Sleep -Seconds 3
} | agora mesh stdio --socket $socket
```

Yanıtta `{"message_id":"m-..."}` görürsünüz. Mesajı okumak için `agent-2` terminalinde aynı satırı bu ajanın soketiyle (Linux ve macOS’ta `~/.agora/m/agent-2.sock`) ve `inbox` aracıyla (`"name":"inbox","arguments":{}`) çalıştırın. İkinci PowerShell oturumunda `$agoraHome` değişkenini yeniden ayarlayıp `$socket = Join-Path $agoraHome 'm\agent-2.sock'` kullanın. Aynı yöntemle `task_create` aracına `{"title":"Try the board"}` göndererek projenin panosuna kart ekleyebilirsiniz. `AGORA_HOME` tanımlıysa soketler `$AGORA_HOME/m` altındadır.

## Sorun giderme

| Gördüğünüz durum | Yapılacak işlem |
| --- | --- |
| **Ajanlarla paylaşılanlar** altında **Ekle** veya **Agora rehberini paylaş** görünmüyor | Tarayıcının cihaz anahtarı yok. Ayarlar’ı kendi tarayıcınızda açın. |
| “Ajanlarla yalnızca sahip sunucu paylaşabilir.” | Paylaşımı Agora’nın sahibinden isteyin. |
| “Ad, küçük harf, rakam ve kısa çizgiden oluşur. En çok 64 karakter olabilir.” | Adı tam olarak `agora-mesh` yazın. |
| “Ajanın bunu ne zaman kullanacağını tek satırda ve en fazla 512 baytla açıklayın.” | Açıklamayı tek satırda, tırnak işaretleri olmadan yapıştırın. |
| “Ekranda görünmeyen veya metnin yönünü değiştiren bir karakter var.” | O bölümü yapıştırmak yerine yeniden yazın. |
| Bir makine “Bu makine paylaşımı yapan cihaza güvenmiyor” diyerek reddetti | O makinede tarayıcınıza güvenin (`agora node trust --from-hub`). Ardından ajanı yeniden başlatın. |
| Terminalde Mesh’i denerken `mesh.outside_agent` hatası | Terminal, ajanın kendi süreçlerinden biri değil. Çağrıyı ajan terminalinin içinde çalıştırın (5. adım). |
| Ajan beceriyi tanımıyor | Ajan siz paylaşmadan önce başlatılmış veya türü beceri yüklemiyor olabilir (3. adım). Ajanı yeniden başlatın ya da projenin talimat dosyasını kullanın. |

Beceride adı geçen araçlar için `agora manual mesh` ve `agora manual board` komutlarıyla tam başvuru bilgilerini okuyabilirsiniz.
